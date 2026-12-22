//! Bounded volatile filesystem for early shell development.
//! Files live in RAM only and are discarded at reboot.
const MAX_NODES: usize = 32;
const PATH_CAP: usize = 96;
const DATA_CAP: usize = 512;

#[derive(Clone, Copy)]
struct Node {
    used: bool, directory: bool,
    path: [u8; PATH_CAP], path_len: usize,
    data: [u8; DATA_CAP], data_len: usize,
}
impl Node {
    const EMPTY: Self = Self { used:false, directory:false, path:[0;PATH_CAP], path_len:0, data:[0;DATA_CAP], data_len:0 };
    fn path(&self) -> &str { core::str::from_utf8(&self.path[..self.path_len]).unwrap_or("") }
}
struct RamFs { nodes: [Node; MAX_NODES] }
impl RamFs {
    const fn new() -> Self {
        let mut nodes = [Node::EMPTY; MAX_NODES];
        nodes[0].used = true; nodes[0].directory = true;
        nodes[0].path[0] = b'/'; nodes[0].path_len = 1;
        Self { nodes }
    }
    fn find(&self, path: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.used && n.path() == path)
    }
    fn create(&mut self, path: &str, directory: bool) -> Result<(), &'static str> {
        if path == "/" || !path.starts_with('/') || path.len() >= PATH_CAP || path.ends_with('/') || path[1..].split('/').any(|p| p.is_empty() || p=="." || p=="..") { return Err("invalid path"); }
        if self.find(path).is_some() { return Err("already exists"); }
        let parent = match path.rfind('/') { Some(0) => "/", Some(i) => &path[..i], _ => "/" };
        let pi = self.find(parent).ok_or("parent directory does not exist")?;
        if !self.nodes[pi].directory { return Err("parent is not a directory"); }
        let i = self.nodes.iter().position(|n| !n.used).ok_or("filesystem is full")?;
        let mut node = Node::EMPTY; node.used=true; node.directory=directory;
        node.path_len=path.len(); node.path[..path.len()].copy_from_slice(path.as_bytes());
        self.nodes[i]=node; Ok(())
    }
    fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), &'static str> {
        if bytes.len()>DATA_CAP { return Err("file too large (512-byte limit)"); }
        let i = match self.find(path) { Some(i)=>i, None=>{ self.create(path,false)?; self.find(path).ok_or("create failed")? } };
        if self.nodes[i].directory { return Err("is a directory"); }
        self.nodes[i].data[..bytes.len()].copy_from_slice(bytes);
        self.nodes[i].data_len=bytes.len(); Ok(())
    }
    fn remove(&mut self, path: &str) -> Result<(), &'static str> {
        if path=="/" { return Err("cannot remove root"); }
        let i=self.find(path).ok_or("not found")?;
        if self.nodes[i].directory {
            for n in self.nodes.iter().filter(|n| n.used) {
                let p=n.path();
                if p.len()>path.len() && p.starts_with(path) && p.as_bytes().get(path.len())==Some(&b'/') { return Err("directory is not empty"); }
            }
        }
        self.nodes[i]=Node::EMPTY; Ok(())
    }
}
static mut FS: RamFs = RamFs::new();
fn access<R>(f: impl FnOnce(&mut RamFs)->R)->R {
    // Early kernel shell is single-core and non-preemptive.
    unsafe { f(&mut *core::ptr::addr_of_mut!(FS)) }
}
pub fn normalize<'a>(input:&str,cwd:&str,out:&'a mut [u8;PATH_CAP])->Result<&'a str,&'static str>{
    let mut joined=[0u8;PATH_CAP*2]; let mut n=0;
    let source=if input.starts_with('/') { input } else if cwd=="/" { input } else { return normalize_join(cwd,input,out); };
    for b in source.bytes(){ if n==joined.len(){return Err("path too long")} joined[n]=b;n+=1; }
    normalize_parts(core::str::from_utf8(&joined[..n]).map_err(|_|"invalid path")?,out)
}
fn normalize_join<'a>(base:&str,input:&str,out:&'a mut [u8;PATH_CAP])->Result<&'a str,&'static str>{
    let mut joined=[0u8;PATH_CAP*2];let mut n=0;
    for b in base.bytes().chain(core::iter::once(b'/')).chain(input.bytes()){if n==joined.len(){return Err("path too long")}joined[n]=b;n+=1;}
    normalize_parts(core::str::from_utf8(&joined[..n]).map_err(|_|"invalid path")?,out)
}
fn normalize_parts<'a>(source:&str,out:&'a mut [u8;PATH_CAP])->Result<&'a str,&'static str>{
    let mut parts:[&str;32]=["";32];let mut count:usize=0;
    for p in source.split('/') { match p { ""|"."=>{}, ".."=>count=count.saturating_sub(1), v=>{if count==32{return Err("too many path components")}parts[count]=v;count+=1;} } }
    let mut n=0;out[n]=b'/';n+=1;
    for (i,p) in parts[..count].iter().enumerate(){if i>0{if n>=PATH_CAP{return Err("path too long")}out[n]=b'/';n+=1;}if n+p.len()>=PATH_CAP{return Err("path too long")}out[n..n+p.len()].copy_from_slice(p.as_bytes());n+=p.len();}
    core::str::from_utf8(&out[..n]).map_err(|_|"invalid path")
}
pub fn exists(p:&str)->bool{access(|fs|fs.find(p).is_some())}
pub fn is_dir(p:&str)->bool{access(|fs|fs.find(p).map(|i|fs.nodes[i].directory).unwrap_or(false))}
pub fn mkdir(p:&str)->Result<(),&'static str>{access(|fs|fs.create(p,true))}
pub fn touch(p:&str)->Result<(),&'static str>{access(|fs|match fs.find(p){Some(i) if fs.nodes[i].directory=>Err("is a directory"),Some(_)=>Ok(()),None=>fs.create(p,false)})}
pub fn write(p:&str,b:&[u8])->Result<(),&'static str>{access(|fs|fs.write(p,b))}
pub fn read(p:&str,out:&mut [u8;DATA_CAP])->Result<usize,&'static str>{access(|fs|{let i=fs.find(p).ok_or("not found")?;if fs.nodes[i].directory{return Err("is a directory")}let n=fs.nodes[i].data_len;out[..n].copy_from_slice(&fs.nodes[i].data[..n]);Ok(n)})}
pub fn remove(p:&str)->Result<(),&'static str>{access(|fs|fs.remove(p))}
pub fn list(p:&str,mut emit:impl FnMut(&str,bool))->Result<(),&'static str>{access(|fs|{let i=fs.find(p).ok_or("not found")?;if !fs.nodes[i].directory{return Err("not a directory")}for node in fs.nodes.iter().filter(|n|n.used){let full=node.path();if full==p{continue}let rest=if p=="/"{full.strip_prefix('/').unwrap_or("")}else{match full.strip_prefix(p){Some(s) if s.starts_with('/')=>&s[1..],_=>continue}};if !rest.is_empty()&&!rest.contains('/'){emit(rest,node.directory)}}Ok(())})}
