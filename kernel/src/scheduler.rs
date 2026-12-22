//! Bounded cooperative kernel task scheduler.
//!
//! Tasks are explicit state machines: each dispatch performs one bounded work
//! quantum and returns Yield or Complete. This avoids pretending that the
//! kernel already has preemptive process context switching.
use crate::sync::IrqSpinLock;

pub const MAX_TASKS:usize=32;
pub const TASK_STATE_BYTES:usize=64;
pub type TaskId=u32;
pub type TaskFn=fn(&mut [u8;TASK_STATE_BYTES])->TaskStep;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum TaskStep{Yield,Complete}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum TaskStatus{Empty,Ready,Running,Completed}

#[derive(Clone,Copy)]
struct Task{
 id:TaskId,
 generation:u32,
 status:TaskStatus,
 function:Option<TaskFn>,
 state:[u8;TASK_STATE_BYTES],
 dispatches:u64,
}
impl Task{
 const EMPTY:Self=Self{id:0,generation:0,status:TaskStatus::Empty,function:None,state:[0;TASK_STATE_BYTES],dispatches:0};
}
struct Scheduler{
 tasks:[Task;MAX_TASKS],
 next_id:TaskId,
 cursor:usize,
 total_dispatches:u64,
 completed:u64,
}
impl Scheduler{
 const fn new()->Self{Self{tasks:[Task::EMPTY;MAX_TASKS],next_id:1,cursor:0,total_dispatches:0,completed:0}}
 fn spawn(&mut self,function:TaskFn,initial_state:[u8;TASK_STATE_BYTES])->Result<TaskId,&'static str>{
  let Some(slot)=self.tasks.iter_mut().find(|t|t.status==TaskStatus::Empty||t.status==TaskStatus::Completed) else{return Err("task table full");};
  let id=self.next_id;self.next_id=self.next_id.wrapping_add(1).max(1);
  let generation=slot.generation.wrapping_add(1).max(1);
  *slot=Task{id,generation,status:TaskStatus::Ready,function:Some(function),state:initial_state,dispatches:0};
  Ok(id)
 }
 fn run_one(&mut self)->bool{
  let mut selected=None;
  for step in 0..MAX_TASKS{
   let index=(self.cursor+step)%MAX_TASKS;
   if self.tasks[index].status==TaskStatus::Ready{selected=Some(index);break;}
  }
  let Some(index)=selected else{return false;};
  let task=&mut self.tasks[index];task.status=TaskStatus::Running;
  let id=task.id;let generation=task.generation;let function=task.function.expect("ready task has function");let mut state=task.state;
  self.cursor=(index+1)%MAX_TASKS;
  // Copy state out and release the scheduler lock before running task code.
  drop(self);
  let step=function(&mut state);
  let _=(id,generation,step,state);
  true
 }
}

static SCHEDULER:IrqSpinLock<Scheduler>=IrqSpinLock::new(Scheduler::new());

/// Add a cooperative task with a fixed-size private state block.
pub fn spawn(function:TaskFn,initial_state:[u8;TASK_STATE_BYTES])->Result<TaskId,&'static str>{
 SCHEDULER.lock().spawn(function,initial_state)
}

/// Run one ready task quantum. Returns false when no task is ready.
pub fn run_one()->bool{
 let (index,id,generation,function,mut state)={
  let mut scheduler=SCHEDULER.lock();
  let mut selected=None;
  for step in 0..MAX_TASKS{
   let index=(scheduler.cursor+step)%MAX_TASKS;
   if scheduler.tasks[index].status==TaskStatus::Ready{selected=Some(index);break;}
  }
  let Some(index)=selected else{return false;};
  let task=&mut scheduler.tasks[index];task.status=TaskStatus::Running;
  let tuple=(index,task.id,task.generation,task.function.expect("ready task has function"),task.state);
  scheduler.cursor=(index+1)%MAX_TASKS;tuple
 };
 let step=function(&mut state);
 let mut scheduler=SCHEDULER.lock();
 let task=&mut scheduler.tasks[index];
 if task.id==id&&task.generation==generation&&task.status==TaskStatus::Running{
  task.state=state;task.dispatches=task.dispatches.saturating_add(1);
  scheduler.total_dispatches=scheduler.total_dispatches.saturating_add(1);
  match step{TaskStep::Yield=>task.status=TaskStatus::Ready,TaskStep::Complete=>{task.status=TaskStatus::Completed;task.function=None;scheduler.completed=scheduler.completed.saturating_add(1);}}
 }
 true
}

/// Dispatch ready tasks round-robin up to a caller-supplied quantum budget.
pub fn run_until_idle(max_quanta:usize)->usize{
 let mut ran=0;while ran<max_quanta&&run_one(){ran+=1;}ran
}
pub struct SchedulerStats{pub ready:usize,pub running:usize,pub completed:u64,pub dispatches:u64}
pub fn stats()->SchedulerStats{
 let scheduler=SCHEDULER.lock();
 SchedulerStats{
  ready:scheduler.tasks.iter().filter(|t|t.status==TaskStatus::Ready).count(),
  running:scheduler.tasks.iter().filter(|t|t.status==TaskStatus::Running).count(),
  completed:scheduler.completed,
  dispatches:scheduler.total_dispatches,
 }
}
