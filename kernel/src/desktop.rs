//! Retained-mode desktop state: windows, focus, workspaces and pointer interaction.
//! Rendering is deliberately separate so this model can be unit-tested without a framebuffer.

pub const MAX_WINDOWS: usize = 8;
pub const WORKSPACES: u8 = 4;
pub const TITLE_HEIGHT: u64 = 34;
pub const BORDER: u64 = 1;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum LayoutMode { Tiling, Floating }
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum ThemeId { Midnight, Nord, Light }

/// Stable on-disk representation for user-selectable desktop preferences.
/// Storage is separate: a caller must only report success after a durable write.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DesktopSettings { pub theme: ThemeId, pub layout: LayoutMode }
impl DesktopSettings {
    pub const ENCODED_LEN: usize = 10;
    const MAGIC: [u8; 4] = *b"SXDS";
    const VERSION: u8 = 1;
    pub const fn defaults() -> Self {
        Self { theme: ThemeId::Midnight, layout: LayoutMode::Tiling }
    }
    pub fn encode(self) -> [u8; Self::ENCODED_LEN] {
        let mut bytes = [0u8; Self::ENCODED_LEN];
        bytes[..4].copy_from_slice(&Self::MAGIC);
        bytes[4] = Self::VERSION;
        bytes[5] = match self.theme { ThemeId::Midnight => 0, ThemeId::Nord => 1, ThemeId::Light => 2 };
        bytes[6] = match self.layout { LayoutMode::Tiling => 0, LayoutMode::Floating => 1 };
        let checksum = Self::checksum(&bytes[..8]);
        bytes[8] = checksum as u8;
        bytes[9] = (checksum >> 8) as u8;
        bytes
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() != Self::ENCODED_LEN { return Err("invalid settings length"); }
        if bytes[..4] != Self::MAGIC { return Err("invalid settings signature"); }
        if bytes[4] != Self::VERSION { return Err("unsupported settings version"); }
        if bytes[7] != 0 { return Err("unsupported settings flags"); }
        let expected = Self::checksum(&bytes[..8]);
        let actual = u16::from_le_bytes([bytes[8], bytes[9]]);
        if actual != expected { return Err("settings checksum mismatch"); }
        let theme = match bytes[5] {
            0 => ThemeId::Midnight, 1 => ThemeId::Nord, 2 => ThemeId::Light,
            _ => return Err("invalid settings theme"),
        };
        let layout = match bytes[6] {
            0 => LayoutMode::Tiling, 1 => LayoutMode::Floating,
            _ => return Err("invalid settings layout"),
        };
        Ok(Self { theme, layout })
    }
    fn checksum(bytes: &[u8]) -> u16 {
        bytes.iter().fold(0x5a3du16, |sum, byte| sum.rotate_left(3) ^ (*byte as u16).wrapping_mul(257))
    }
}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Palette {
    pub background:u32,pub background_alt:u32,pub topbar:u32,pub surface:u32,
    pub surface_alt:u32,pub titlebar:u32,pub dock:u32,pub border:u32,
    pub accent:u32,pub accent_surface:u32,pub text:u32,pub muted:u32,pub shadow:u32,
}
impl ThemeId {
    pub const fn palette(self)->Palette {
        match self {
            Self::Midnight=>Palette{background:0x000b_1220,background_alt:0x000e_1b2b,topbar:0x0010_1928,surface:0x0018_2639,surface_alt:0x0020_3045,titlebar:0x0022_344b,dock:0x0020_3045,border:0x0030_526b,accent:0x0039_d5ff,accent_surface:0x0039_526e,text:0x00e6_edf3,muted:0x00a9_bbd0,shadow:0x0003_0710},
            Self::Nord=>Palette{background:0x00232a36,background_alt:0x002b3442,topbar:0x00272f3d,surface:0x00313c4d,surface_alt:0x003b485c,titlebar:0x003b5066,dock:0x00313c4d,border:0x004b647c,accent:0x0088c0d0,accent_surface:0x003e6477,text:0x00eceff4,muted:0x00c0c8d5,shadow:0x00141a22},
            Self::Light=>Palette{background:0x00e8edf4,background_alt:0x00dce4ee,topbar:0x00f7f9fc,surface:0x00ffffff,surface_alt:0x00e8edf4,titlebar:0x00d7e2ef,dock:0x00f7f9fc,border:0x00b5c4d5,accent:0x00006f9f,accent_surface:0x00c6e4f1,text:0x001d2938,muted:0x005b6c7e,shadow:0x004b5b6c},
        }
    }
}


#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum App {
    Terminal = 1,
    Files = 2,
    Browser = 3,
    Settings = 4,
    Monitor = 5,
}
impl App {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Terminal => "TERMINAL",
            Self::Files => "FILES",
            Self::Browser => "WEB BROWSER",
            Self::Settings => "SETTINGS",
            Self::Monitor => "SYSTEM MONITOR",
        }
    }
    pub const fn description(self) -> &'static str {
        match self {
            Self::Terminal => "Kernel shell integration is being connected.",
            Self::Files => "Browse mounted volumes and user files.",
            Self::Browser => "SATANX WEB - network and HTML engine pending.",
            Self::Settings => "Personalize appearance, input and workspaces.",
            Self::Monitor => "Live CPU, memory and device telemetry.",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rect { pub x:u64, pub y:u64, pub width:u64, pub height:u64 }
impl Rect {
    pub const fn contains(self,x:u64,y:u64)->bool {
        x>=self.x && y>=self.y && x<self.x+self.width && y<self.y+self.height
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Window {
    pub app: App,
    pub bounds: Rect,
    /// Geometry to restore after leaving maximized mode.
    pub restore_bounds: Rect,
    pub workspace: u8,
    pub focused: bool,
    pub visible: bool,
    pub maximized: bool,
}
impl Window {
    const EMPTY: Self = Self {
        app: App::Terminal,
        bounds: Rect{x:0,y:0,width:0,height:0},
        restore_bounds: Rect{x:0,y:0,width:0,height:0},
        workspace: 0, focused:false, visible:false, maximized:false,
    };
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DesktopAction { None, Redraw, Launch(App), WorkspaceChanged(u8) }
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum HoverTarget {
    LauncherButton,LauncherSearch,Dock(App),Workspace(u8),LauncherItem(App),
    Window(App),WindowMinimize(App),WindowMaximize(App),WindowClose(App),Taskbar(App),ContextMenuItem(u8),QuickSettingsItem(u8),
}

pub struct Desktop {
    windows:[Window;MAX_WINDOWS],
    count:usize,
    focused:Option<usize>,
    workspace:u8,
    layout:LayoutMode,
    theme:ThemeId,
    dragging:Option<usize>,
    resizing:Option<usize>,
    drag_offset:(u64,u64),
    pointer:(u64,u64),
    resize_start:(u64,u64,u64,u64),
    screen:(u64,u64),
    cascade:u64,
    launcher_open:bool,
    hovered:Option<HoverTarget>,
    launcher_query:[u8;32],
    launcher_query_len:usize,
    launcher_selection:usize,
    context_menu:Option<(u64,u64)>,
    context_menu_selection:u8,
    quick_settings:bool,
    quick_settings_selection:u8,
}
fn ascii_contains(haystack:&str,needle:&str)->bool {
    if needle.is_empty(){return true;}
    let h=haystack.as_bytes();let n=needle.as_bytes();
    if n.len()>h.len(){return false;}
    for start in 0..=h.len()-n.len() {
        if h[start..start+n.len()].iter().zip(n.iter()).all(|(a,b)|a.to_ascii_lowercase()==b.to_ascii_lowercase()){return true;}
    }
    false
}

impl Desktop {
    pub const fn new(width:u64,height:u64)->Self {
        Self {
            windows:[Window::EMPTY;MAX_WINDOWS],count:0,focused:None,
            workspace:0,layout:LayoutMode::Tiling,theme:ThemeId::Midnight,dragging:None,drag_offset:(0,0),pointer:(0,0),screen:(width,height),
            cascade:0,launcher_open:false,resizing:None,resize_start:(0,0,0,0),hovered:None,launcher_query:[0;32],launcher_query_len:0,launcher_selection:0,context_menu:None,context_menu_selection:0,quick_settings:false,quick_settings_selection:0,
        }
    }
    pub fn windows(&self)->&[Window] { &self.windows[..self.count] }
    pub const fn workspace(&self)->u8 { self.workspace }
    pub const fn layout(&self)->LayoutMode { self.layout }
    pub const fn theme(&self)->ThemeId { self.theme }
    pub const fn settings(&self) -> DesktopSettings {
        DesktopSettings { theme: self.theme, layout: self.layout }
    }
    /// Apply validated preferences without disturbing open windows.
    pub fn apply_settings(&mut self, settings: DesktopSettings) -> DesktopAction {
        let changed = self.theme != settings.theme || self.layout != settings.layout;
        self.theme = settings.theme;
        if self.layout != settings.layout {
            self.layout = settings.layout;
            if self.layout == LayoutMode::Tiling { self.reflow(); }
            else { self.arrange_floating(); }
        }
        if changed { DesktopAction::Redraw } else { DesktopAction::None }
    }
    pub const fn palette(&self)->Palette { self.theme.palette() }
    pub fn cycle_theme(&mut self)->DesktopAction {
        self.theme=match self.theme{ThemeId::Midnight=>ThemeId::Nord,ThemeId::Nord=>ThemeId::Light,ThemeId::Light=>ThemeId::Midnight};
        DesktopAction::Redraw
    }
    pub const fn launcher_open(&self)->bool { self.launcher_open }
    pub const fn hovered(&self)->Option<HoverTarget> { self.hovered }
    pub const fn context_menu(&self)->Option<(u64,u64)> { self.context_menu }
    pub const fn context_menu_selection(&self)->u8 { self.context_menu_selection }
    /// Handle Escape, Up, Down and Enter while the context menu is open.
    pub fn context_menu_key(&mut self,code:u8)->DesktopAction {
        if self.context_menu.is_none(){return DesktopAction::None;}
        match code {
            0x01=>{self.context_menu=None;self.hovered=None;DesktopAction::Redraw}
            0x48=>{self.context_menu_selection=if self.context_menu_selection==0{5}else{self.context_menu_selection-1};self.hovered=Some(HoverTarget::ContextMenuItem(self.context_menu_selection));DesktopAction::Redraw}
            0x50=>{self.context_menu_selection=(self.context_menu_selection+1)%6;self.hovered=Some(HoverTarget::ContextMenuItem(self.context_menu_selection));DesktopAction::Redraw}
            0x1c=>{
                let selected=self.context_menu_selection;
                self.context_menu=None;self.hovered=None;
                match selected {
                    0=>self.open(App::Terminal),1=>self.open(App::Files),2=>self.open(App::Browser),
                    3=>self.open(App::Settings),4=>self.open(App::Monitor),5=>self.toggle_layout(),
                    _=>DesktopAction::None,
                }
            }
            _=>DesktopAction::None,
        }
    }
    pub const fn quick_settings_open(&self)->bool { self.quick_settings }
    pub fn toggle_quick_settings(&mut self)->DesktopAction {
        self.quick_settings=!self.quick_settings;
        if self.quick_settings {
            self.context_menu=None;
            self.launcher_open=false;
            self.launcher_query_len=0;
        }
        self.hovered=None;
        DesktopAction::Redraw
    }
    pub const fn quick_settings_selection(&self)->u8 { self.quick_settings_selection }
    /// Handle PS/2 set-1 Escape, Up, Down and Enter while Quick Settings is open.
    pub fn quick_settings_key(&mut self,code:u8)->DesktopAction {
        if !self.quick_settings { return DesktopAction::None; }
        match code {
            0x01 => {
                self.quick_settings=false;
                self.hovered=None;
                DesktopAction::Redraw
            }
            0x48 => {
                self.quick_settings_selection=if self.quick_settings_selection==0 {5} else {self.quick_settings_selection-1};
                self.hovered=Some(HoverTarget::QuickSettingsItem(self.quick_settings_selection));
                DesktopAction::Redraw
            }
            0x50 => {
                self.quick_settings_selection=(self.quick_settings_selection+1)%6;
                self.hovered=Some(HoverTarget::QuickSettingsItem(self.quick_settings_selection));
                DesktopAction::Redraw
            }
            0x1c => {
                let selected=self.quick_settings_selection;
                self.quick_settings=false;
                self.hovered=None;
                match selected {
                    0=>self.cycle_theme(),
                    1=>self.toggle_layout(),
                    2=>self.open(App::Settings),
                    3=>self.open(App::Monitor),
                    4=>{self.launcher_open=true;self.launcher_query_len=0;self.launcher_selection=0;DesktopAction::Redraw},
                    5=>self.minimize_all_current_workspace(),
                    _=>DesktopAction::None,
                }
            }
            _=>DesktopAction::None,
        }
    }
    pub fn open_context_menu(&mut self,x:u64,y:u64)->DesktopAction {
        let (sw,sh)=self.screen;
        // Desktop popovers are mutually exclusive: a context menu must
        // not remain hidden behind the quick-settings hit-test layer.
        self.launcher_open=false;
        self.launcher_query_len=0;
        self.quick_settings=false;
        self.hovered=None;
        self.context_menu=Some((x.min(sw.saturating_sub(216)),y.min(sh.saturating_sub(260))));
        self.context_menu_selection=0;
        DesktopAction::Redraw
    }
    pub const fn focused_index(&self)->Option<usize> { self.focused }

    fn reflow(&mut self) {
        if self.layout!=LayoutMode::Tiling{return;}
        let mut ids=[0usize;MAX_WINDOWS];let mut count=0usize;
        if let Some(focused)=self.focused {
            if self.windows[focused].visible&&self.windows[focused].workspace==self.workspace {
                ids[count]=focused;count+=1;
            }
        }
        for i in 0..self.count {
            if Some(i)==self.focused {continue;}
            if self.windows[i].visible&&self.windows[i].workspace==self.workspace {
                ids[count]=i;count+=1;
            }
        }
        if count==0{return;}
        let (sw,sh)=self.screen;
        let x=8u64;let y=46u64;let gap=10u64;
        let area_w=sw.saturating_sub(16);let area_h=sh.saturating_sub(116);
        if count==1 {
            self.windows[ids[0]].bounds=Rect{x,y,width:area_w,height:area_h};
        } else {
            let master_w=area_w*55/100;
            self.windows[ids[0]].bounds=Rect{x,y,width:master_w.saturating_sub(gap/2),height:area_h};
            let right_x=x+master_w+gap/2;
            let right_w=area_w.saturating_sub(master_w+gap/2);
            let stack_count=count-1;
            let stack_gap=gap.saturating_mul(stack_count.saturating_sub(1) as u64);
            let row_h=area_h.saturating_sub(stack_gap)/(stack_count as u64);
            for slot in 0..stack_count {
                let top=y+slot as u64*(row_h+gap);
                let height=if slot+1==stack_count{y+area_h-top}else{row_h};
                self.windows[ids[slot+1]].bounds=Rect{x:right_x,y:top,width:right_w,height};
            }
        }
    }
    fn arrange_floating(&mut self) {
        let (sw,sh)=self.screen;
        let width=680.min(sw.saturating_sub(80));
        let height=460.min(sh.saturating_sub(150));
        let mut slot=0u64;
        for i in 0..self.count {
            if !self.windows[i].visible||self.windows[i].workspace!=self.workspace{continue;}
            let step=(slot%5)*28;slot+=1;
            let x=((sw-width)/2+step).min(sw.saturating_sub(width));
            let y=((sh-height)/2+step).min(sh.saturating_sub(height).saturating_sub(48));
            self.windows[i].bounds=Rect{x,y,width,height};
            self.windows[i].maximized=false;
        }
    }
    pub fn launcher_query(&self)->&str { core::str::from_utf8(&self.launcher_query[..self.launcher_query_len]).unwrap_or("") }
    pub fn launcher_matches(&self)->([App;5],usize) {
        let mut apps=[App::Terminal;5];let mut count=0usize;
        for app in [App::Terminal,App::Files,App::Browser,App::Settings,App::Monitor] {
            let aliases=match app {
                App::Terminal=>"shell console command prompt",
                App::Files=>"file manager explorer folders storage",
                App::Browser=>"web internet website",
                App::Settings=>"preferences customize configuration",
                App::Monitor=>"performance resources telemetry system information",
            };
            let query=self.launcher_query();
            if self.launcher_query_len==0
                || ascii_contains(app.title(),query)
                || (self.launcher_query_len>=3 && ascii_contains(aliases,query)) {
                apps[count]=app;count+=1;
            }
        }
        (apps,count)
    }
    pub const fn launcher_selection(&self)->usize { self.launcher_selection }
    pub fn launcher_move_selection(&mut self,delta:i8)->DesktopAction {
        if !self.launcher_open{return DesktopAction::None;}
        let (_,count)=self.launcher_matches();
        if count==0 {self.launcher_selection=0;return DesktopAction::None;}
        self.launcher_selection=if delta<0 {
            if self.launcher_selection==0 {count-1} else {self.launcher_selection-1}
        } else {
            (self.launcher_selection+1)%count
        };
        DesktopAction::Redraw
    }
    pub fn launcher_activate(&mut self)->DesktopAction {
        if !self.launcher_open{return DesktopAction::None;}
        let (apps,count)=self.launcher_matches();
        if count==0{return DesktopAction::None;}
        let app=apps[self.launcher_selection.min(count-1)];
        self.launcher_open=false;self.launcher_query_len=0;self.launcher_selection=0;
        self.open(app)
    }
    pub fn launcher_key(&mut self,byte:u8)->DesktopAction {
        if byte==8||byte==127 {
            if self.launcher_query_len>0 {self.launcher_query_len-=1;self.launcher_query[self.launcher_query_len]=0;return DesktopAction::Redraw;}
            return DesktopAction::None;
        }
        if byte==10||byte==13 {
            return self.launcher_activate();
        }
        if (0x20..=0x7e).contains(&byte)&&self.launcher_query_len<31 {
            self.launcher_query[self.launcher_query_len]=byte.to_ascii_lowercase();
            self.launcher_query_len+=1;self.launcher_selection=0;
            return DesktopAction::Redraw;
        }
        DesktopAction::None
    }
    pub fn close_launcher(&mut self)->DesktopAction {
        if self.launcher_open {self.launcher_open=false;self.launcher_query_len=0;self.launcher_selection=0;DesktopAction::Redraw}else{DesktopAction::None}
    }
    pub fn toggle_layout(&mut self)->DesktopAction {
        if self.layout==LayoutMode::Tiling {
            self.layout=LayoutMode::Floating;self.arrange_floating();
        } else {
            self.layout=LayoutMode::Tiling;self.reflow();
        }
        DesktopAction::Redraw
    }
    fn hit_test(&self,x:u64,y:u64)->Option<HoverTarget> {
        let (sw,sh)=self.screen;
        if self.quick_settings {
            if x>=30&&x<302&&y>=94&&y<94+6*38 {
                let row=((y-94)/38) as u8;
                if row<6{return Some(HoverTarget::QuickSettingsItem(row));}
            }
            return None;
        }
        if let Some((mx,my))=self.context_menu {
            if x>=mx+8&&x<mx+200&&y>=my+38&&y<my+242 {
                let row=((y-(my+38))/34) as u8;
                if row<6{return Some(HoverTarget::ContextMenuItem(row));}
            }
            return None;
        }
        if self.launcher_open {
            let search_top=sh.saturating_sub(360)+48;
            if x>=30&&x<306&&y>=search_top&&y<search_top+34{return Some(HoverTarget::LauncherSearch);}
            let top=sh.saturating_sub(360)+92;
            let (apps,count)=self.launcher_matches();
            if x>=30&&x<306&&y>=top&&y<top+count as u64*46 {
                let row=((y-top)/46) as usize;
                return Some(HoverTarget::LauncherItem(apps[row]));
            }
            return None;
        }
        if y>=sh.saturating_sub(26) {
            let mut task_x=sw/2-220;
            for win in self.windows[..self.count].iter() {
                if win.workspace!=self.workspace{continue;}
                if x>=task_x&&x<task_x+44{return Some(HoverTarget::Taskbar(win.app));}
                task_x=task_x.saturating_add(48);
            }
        }
        if y>=sh.saturating_sub(62) {
            if x<100{return Some(HoverTarget::LauncherButton);}
            let left=sw/2-166;
            if x>=left&&x<left+5*66 {
                let slot=((x-left)/66).min(4);
                return Some(HoverTarget::Dock(match slot{0=>App::Terminal,1=>App::Files,2=>App::Browser,3=>App::Settings,_=>App::Monitor}));
            }
        }
        if y<38&&x>=sw.saturating_sub(220) {
            return Some(HoverTarget::Workspace(((x-(sw-220))/48).min(3) as u8));
        }
        for i in (0..self.count).rev() {
            let win=self.windows[i];
            if !win.visible||win.workspace!=self.workspace||!win.bounds.contains(x,y){continue;}
            if y<win.bounds.y+TITLE_HEIGHT {
                if x>=win.bounds.x+win.bounds.width.saturating_sub(34){return Some(HoverTarget::WindowClose(win.app));}
                if x>=win.bounds.x+win.bounds.width.saturating_sub(70){return Some(HoverTarget::WindowMaximize(win.app));}
                if x>=win.bounds.x+win.bounds.width.saturating_sub(104){return Some(HoverTarget::WindowMinimize(win.app));}
            }
            return Some(HoverTarget::Window(win.app));
        }
        None
    }
    fn focus(&mut self,index:usize) {
        if let Some(old)=self.focused { self.windows[old].focused=false; }
        self.focused=Some(index);
        self.windows[index].focused=true;
        // Move focused window to the end: draw order is back-to-front.
        if index+1<self.count {
            let win=self.windows[index];
            for i in index..self.count-1 { self.windows[i]=self.windows[i+1]; }
            self.windows[self.count-1]=win;
            self.focused=Some(self.count-1);
        }
        self.reflow();
    }
    pub fn open(&mut self,app:App)->DesktopAction {
        if let Some(i)=self.windows[..self.count].iter().position(|w|w.app==app&&w.workspace==self.workspace) {
            self.windows[i].visible=true;
            self.focus(i); return DesktopAction::Redraw;
        }
        if self.count==MAX_WINDOWS { return DesktopAction::None; }
        let (sw,sh)=self.screen;
        let width=if sw<800 {sw.saturating_sub(24)} else {680.min(sw.saturating_sub(80))};
        let height=if sh<560 {sh.saturating_sub(100)} else {460.min(sh.saturating_sub(150))};
        let step=(self.cascade%5)*24; self.cascade=self.cascade.wrapping_add(1);
        let x=((sw-width)/2+step).min(sw.saturating_sub(width));
        let y=(sh-height)/2+step;
        let bounds=Rect{x,y,width,height};
        self.windows[self.count]=Window{
            app,bounds,restore_bounds:bounds,workspace:self.workspace,
            focused:false,visible:true,maximized:false,
        };
        self.count+=1; self.focus(self.count-1);
        DesktopAction::Launch(app)
    }
    /// Clicking the dock icon for the active app toggles its window off.
    /// Clicking another or minimized app focuses/restores it.
    pub fn activate_from_dock(&mut self,app:App)->DesktopAction {
        if let Some(i)=self.focused {
            if self.windows[i].visible
                && self.windows[i].workspace==self.workspace
                && self.windows[i].app==app {
                return self.minimize_focused();
            }
        }
        self.open(app)
    }
    /// Minimize every visible window on the active workspace.
    /// Windows on other workspaces are left untouched and remain restorable
    /// from their taskbar entries or dock icons.
    pub fn minimize_all_current_workspace(&mut self)->DesktopAction {
        let mut changed=false;
        for win in &mut self.windows[..self.count] {
            if win.workspace==self.workspace && win.visible {
                win.visible=false;
                win.focused=false;
                changed=true;
            }
        }
        if !changed{return DesktopAction::None;}
        self.focused=None;
        self.dragging=None;
        self.resizing=None;
        DesktopAction::Redraw
    }
    pub fn minimize_focused(&mut self)->DesktopAction {
        let Some(i)=self.focused else{return DesktopAction::None};
        self.windows[i].visible=false;
        self.windows[i].focused=false;
        self.focused=None;
        self.dragging=None;
        self.resizing=None;
        if let Some(next)=(0..self.count).rev().find(|n|self.windows[*n].visible&&self.windows[*n].workspace==self.workspace) {
            self.focused=Some(next);self.windows[next].focused=true;
        }
        self.reflow();
        DesktopAction::Redraw
    }
    pub fn focus_next(&mut self)->DesktopAction {
        let candidates:usize=(0..self.count).filter(|i|self.windows[*i].visible&&self.windows[*i].workspace==self.workspace).count();
        if candidates==0{return DesktopAction::None;}
        let current=self.focused;
        let next=match current {
            Some(i)=>(i+1..self.count).find(|n|self.windows[*n].visible&&self.windows[*n].workspace==self.workspace)
                .or_else(||(0..=i).find(|n|self.windows[*n].visible&&self.windows[*n].workspace==self.workspace)),
            None=>(0..self.count).find(|n|self.windows[*n].visible&&self.windows[*n].workspace==self.workspace),
        };
        if let Some(i)=next {self.focus(i);DesktopAction::Redraw}else{DesktopAction::None}
    }
    /// Cycle focus backwards through visible windows on the active workspace.
    pub fn focus_previous(&mut self)->DesktopAction {
        let candidates=(0..self.count).filter(|i|self.windows[*i].visible&&self.windows[*i].workspace==self.workspace).count();
        if candidates<2||self.focused.is_none(){return DesktopAction::None;}
        // focus() raises the selected window to the end of the draw order.
        // Walk forward N-1 times to move one position backwards in the
        // stable cycling order despite that z-order mutation.
        for _ in 0..candidates-1 { self.focus_next(); }
        DesktopAction::Redraw
    }
    /// Route mouse-wheel input to the desktop region beneath the pointer.
    /// The workspace strip changes workspaces; the bottom taskbar cycles focus.
    pub fn scroll_at(&mut self,x:u64,y:u64,wheel:i8)->DesktopAction {
        if wheel==0{return DesktopAction::None;}
        let (sw,sh)=self.screen;
        if y<38 && x>=sw.saturating_sub(220) {
            let current=self.workspace;
            let next=if wheel>0 {
                current.saturating_sub(1)
            } else {
                (current+1).min(WORKSPACES-1)
            };
            self.switch_workspace(next)
        } else if y>=sh.saturating_sub(62) {
            if wheel>0 {self.focus_previous()} else {self.focus_next()}
        } else {
            DesktopAction::None
        }
    }
    pub fn close_focused(&mut self)->DesktopAction {
        let Some(i)=self.focused else{return DesktopAction::None};
        for n in i..self.count-1 { self.windows[n]=self.windows[n+1]; }
        self.count-=1; self.windows[self.count]=Window::EMPTY;
        self.focused=None; self.dragging=None; self.resizing=None;
        // Closing a window must never transfer focus to a hidden window or
        // a window belonging to another workspace.
        if let Some(next)=(0..self.count).rev().find(|n| {
            self.windows[*n].visible && self.windows[*n].workspace==self.workspace
        }) {
            self.focused=Some(next);
            self.windows[next].focused=true;
        }
        self.reflow();
        DesktopAction::Redraw
    }
    /// Move the focused window to the adjacent workspace, wrapping at either end.
    pub fn move_focused_to_adjacent_workspace(&mut self,delta:i8)->DesktopAction {
        if delta==0{return DesktopAction::None;}
        let target=if delta<0 {
            if self.workspace==0 {WORKSPACES-1} else {self.workspace-1}
        } else {
            (self.workspace+1)%WORKSPACES
        };
        self.move_focused_to_workspace(target)
    }
    /// Move the focused window to another workspace without leaving the current one.
    pub fn move_focused_to_workspace(&mut self,workspace:u8)->DesktopAction {
        if workspace>=WORKSPACES{return DesktopAction::None;}
        let Some(index)=self.focused else{return DesktopAction::None;};
        if self.windows[index].workspace==workspace{return DesktopAction::None;}
        self.windows[index].workspace=workspace;
        self.windows[index].focused=false;
        self.focused=None;
        self.dragging=None;
        self.resizing=None;
        if let Some(next)=(0..self.count).rev().find(|i| {
            self.windows[*i].visible && self.windows[*i].workspace==self.workspace
        }) {
            self.focused=Some(next);
            self.windows[next].focused=true;
        }
        self.reflow();
        DesktopAction::Redraw
    }
    /// Cycle to the adjacent workspace, wrapping at either end.
    pub fn cycle_workspace(&mut self,delta:i8)->DesktopAction {
        if delta==0{return DesktopAction::None;}
        let next=if delta<0 {
            if self.workspace==0 {WORKSPACES-1} else {self.workspace-1}
        } else {
            (self.workspace+1)%WORKSPACES
        };
        self.switch_workspace(next)
    }
    pub fn switch_workspace(&mut self,workspace:u8)->DesktopAction {
        if workspace>=WORKSPACES || workspace==self.workspace{return DesktopAction::None;}
        self.workspace=workspace;
        self.dragging=None;
        self.resizing=None;
        self.hovered=None;
        self.launcher_open=false;
        self.launcher_query_len=0;
        self.context_menu=None;
        self.quick_settings=false;
        self.focused=None;
        for i in 0..self.count { self.windows[i].focused=false; }
        if let Some(i)=(0..self.count).rev().find(|i|self.windows[*i].visible&&self.windows[*i].workspace==workspace) {
            self.focused=Some(i); self.windows[i].focused=true;
        }
        self.reflow();
        DesktopAction::WorkspaceChanged(workspace)
    }
    /// Restore the focused window only when it is currently maximized.
    pub fn restore_focused(&mut self)->DesktopAction {
        if let Some(i)=self.focused {
            if self.windows[i].maximized{return self.toggle_maximize();}
        }
        DesktopAction::None
    }
    /// Snap the focused window to the left or right half of the usable desktop.
    pub fn snap_focused(&mut self,right:bool)->DesktopAction {
        let Some(i)=self.focused else{return DesktopAction::None};
        let (sw,sh)=self.screen;
        if sw<64||sh<120{return DesktopAction::None;}
        self.layout=LayoutMode::Floating;
        let win=&mut self.windows[i];
        if !win.maximized {win.restore_bounds=win.bounds;}
        let half=sw/2;
        win.bounds=if right {
            Rect{x:half+4,y:46,width:sw.saturating_sub(half+12),height:sh.saturating_sub(116)}
        } else {
            Rect{x:8,y:46,width:half.saturating_sub(12),height:sh.saturating_sub(116)}
        };
        win.maximized=true;
        DesktopAction::Redraw
    }
    pub fn toggle_maximize(&mut self)->DesktopAction {
        let Some(i)=self.focused else{return DesktopAction::None};
        self.layout=LayoutMode::Floating;
        let (sw,sh)=self.screen;
        let win=&mut self.windows[i];
        if win.maximized {
            let saved=win.restore_bounds;
            let width=saved.width.min(sw.saturating_sub(16)).max(1);
            let height=saved.height.min(sh.saturating_sub(94)).max(1);
            let x=saved.x.min(sw.saturating_sub(width));
            let max_y=sh.saturating_sub(height).saturating_sub(48).max(38);
            let y=saved.y.clamp(38,max_y);
            win.bounds=Rect{x,y,width,height};
            win.maximized=false;
        } else {
            win.restore_bounds=win.bounds;
            win.bounds=Rect{x:8,y:46,width:sw.saturating_sub(16),height:sh.saturating_sub(116)};
            win.maximized=true;
        }
        DesktopAction::Redraw
    }
    pub fn pointer_down(&mut self,x:u64,y:u64)->DesktopAction {
        self.pointer=(x,y);
        let (sw,sh)=self.screen;
        if self.quick_settings {
            if y<38&&x<170 {
                self.quick_settings=false;
                self.hovered=None;
                return DesktopAction::Redraw;
            }
            if x>=30&&x<302&&y>=94&&y<94+6*38 {
                self.quick_settings=false;
                self.hovered=None;
                return match ((y-94)/38) as u8 {
                    0=>self.cycle_theme(),1=>self.toggle_layout(),2=>self.open(App::Settings),
                    3=>self.open(App::Monitor),4=>{self.launcher_open=true;self.launcher_query_len=0;self.launcher_selection=0;DesktopAction::Redraw},
                    5=>self.minimize_all_current_workspace(),
                    _=>DesktopAction::Redraw,
                };
            }
            // An outside click only dismisses the popover. It must not
            // activate a window or dock item underneath the overlay.
            self.quick_settings=false;
            self.hovered=None;
            return DesktopAction::Redraw;
        }
        if y<38&&x<170 {
            self.quick_settings=!self.quick_settings;
            if self.quick_settings {self.context_menu=None;self.launcher_open=false;}
            return DesktopAction::Redraw;
        }
        if let Some((mx,my))=self.context_menu {
            self.context_menu=None;
            self.hovered=None;
            if x>=mx+8&&x<mx+200&&y>=my+38&&y<my+242 {
                let row=((y-(my+38))/34) as u8;
                return match row {
                    0=>self.open(App::Terminal),1=>self.open(App::Files),2=>self.open(App::Browser),
                    3=>self.open(App::Settings),4=>self.open(App::Monitor),5=>self.toggle_layout(),_=>DesktopAction::Redraw,
                };
            }
            // Consume outside clicks so they cannot leak through the menu.
            return DesktopAction::Redraw;
        }
        if self.launcher_open {
            let search_top=sh.saturating_sub(360)+48;
            if x>=30&&x<306&&y>=search_top&&y<search_top+34{return DesktopAction::Redraw;}
            let top=sh.saturating_sub(360)+92;
            let (apps,count)=self.launcher_matches();
            if x>=30&&x<306&&y>=top&&y<top+count as u64*46 {
                let row=((y-top)/46) as usize;
                let app=apps[row];
                self.launcher_open=false;self.launcher_query_len=0;
                return self.open(app);
            }
            return self.close_launcher();
        }
        if y>=sh.saturating_sub(26) {
            let mut task_x=sw/2-220;
            for win in self.windows[..self.count].iter() {
                if win.workspace!=self.workspace{continue;}
                if x>=task_x&&x<task_x+44 {
                    return self.open(win.app);
                }
                task_x=task_x.saturating_add(48);
            }
        }
        if y>=sh.saturating_sub(62) {
            if x<100 { self.launcher_open=true; return DesktopAction::Redraw; }
            let dock_left=sw/2-166;
            let slot=((x.saturating_sub(dock_left))/66).min(4);
            if x>=dock_left && x<dock_left+5*66 {
                let app=match slot {0=>App::Terminal,1=>App::Files,2=>App::Browser,3=>App::Settings,_=>App::Monitor};
                return self.activate_from_dock(app);
            }
        }
        if y<38 && x>=sw.saturating_sub(220) {
            let ws=((x-(sw-220))/48).min(3) as u8;
            return self.switch_workspace(ws);
        }
        for i in (0..self.count).rev() {
            let w=self.windows[i];
            if !w.visible||w.workspace!=self.workspace||!w.bounds.contains(x,y){continue;}
            self.focus(i);
            let i=self.focused.unwrap();
            let win=self.windows[i];
            if win.app==App::Settings && y>=win.bounds.y+100 && y<win.bounds.y+100+4*54 {
                let row=((y-(win.bounds.y+100))/54) as u8;
                match row {0=>self.theme=ThemeId::Midnight,1=>self.theme=ThemeId::Nord,2=>self.theme=ThemeId::Light,_=>{return self.toggle_layout();}}
                return DesktopAction::Redraw;
            }
            if !win.maximized
                && x>=win.bounds.x+win.bounds.width.saturating_sub(18)
                && y>=win.bounds.y+win.bounds.height.saturating_sub(18) {
                self.layout=LayoutMode::Floating;
                self.resizing=Some(i);
                self.resize_start=(x,y,win.bounds.width,win.bounds.height);
                return DesktopAction::Redraw;
            }
            if y<win.bounds.y+TITLE_HEIGHT {
                if x>=win.bounds.x+win.bounds.width.saturating_sub(34) {
                    return self.close_focused();
                }
                if x>=win.bounds.x+win.bounds.width.saturating_sub(70) {
                    return self.toggle_maximize();
                }
                if x>=win.bounds.x+win.bounds.width.saturating_sub(104) {
                    return self.minimize_focused();
                }
                if win.maximized {
                    // Restore under the pointer, keeping its relative position
                    // across the titlebar, then continue the same drag.
                    let saved=win.restore_bounds;
                    let relative_x=x.saturating_sub(win.bounds.x);
                    let offset_x=relative_x.saturating_mul(saved.width)
                        .checked_div(win.bounds.width.max(1)).unwrap_or(0)
                        .min(saved.width.saturating_sub(40));
                    let offset_y=y.saturating_sub(win.bounds.y).min(20);
                    self.toggle_maximize();
                    let current=self.windows[i].bounds;
                    let nx=x.saturating_sub(offset_x).min(sw.saturating_sub(current.width));
                    let ny=y.saturating_sub(offset_y).clamp(38,sh.saturating_sub(current.height).saturating_sub(48));
                    self.windows[i].bounds.x=nx;self.windows[i].bounds.y=ny;
                    // If this drag began maximized, preserve the restored
                    // and repositioned geometry when a later edge snap is
                    // undone. Ordinary drags keep the pre-drag geometry.
                    self.windows[i].restore_bounds=self.windows[i].bounds;
                    self.dragging=Some(i);
                    self.drag_offset=(x-nx,y-ny);
                } else {
                    let old=win.bounds;
                    self.windows[i].restore_bounds=old;
                    if self.layout==LayoutMode::Tiling { self.toggle_layout(); }
                    let current=self.windows[i].bounds;
                    let offset_x=x.saturating_sub(old.x).min(current.width.saturating_sub(40));
                    let offset_y=y.saturating_sub(old.y).min(20);
                    let nx=x.saturating_sub(offset_x).min(sw.saturating_sub(current.width));
                    let ny=y.saturating_sub(offset_y).clamp(38,sh.saturating_sub(current.height).saturating_sub(48));
                    self.windows[i].bounds.x=nx;self.windows[i].bounds.y=ny;
                    self.dragging=Some(i);
                    self.drag_offset=(x-nx,y-ny);
                }
            }
            return DesktopAction::Redraw;
        }
        let changed=self.focused.is_some();
        self.focused=None;
        for i in 0..self.count { self.windows[i].focused=false; }
        if changed { DesktopAction::Redraw } else { DesktopAction::None }
    }
    pub fn pointer_move(&mut self,x:u64,y:u64)->DesktopAction {
        self.pointer=(x,y);
        if let Some(i)=self.resizing {
            let (sw,sh)=self.screen;
            let (sx,sy,start_w,start_h)=self.resize_start;
            let w=&mut self.windows[i];            let dx=x as i64-sx as i64;
            let dy=y as i64-sy as i64;
            let max_w=sw.saturating_sub(w.bounds.x).max(320);
            let max_h=sh.saturating_sub(w.bounds.y).saturating_sub(48).max(220);
            w.bounds.width=(start_w as i64+dx).clamp(320,max_w as i64) as u64;
            w.bounds.height=(start_h as i64+dy).clamp(220,max_h as i64) as u64;
            return DesktopAction::Redraw;
        }
        if let Some(i)=self.dragging {
            let (sw,sh)=self.screen; let w=&mut self.windows[i];
            let nx=x.saturating_sub(self.drag_offset.0).min(sw.saturating_sub(w.bounds.width));
            // Keep the window below the top bar. Workspace drops use the
            // independently tracked pointer position, not the window bounds.
            let max_y=sh.saturating_sub(w.bounds.height).saturating_sub(48).max(38);
            let ny=y.saturating_sub(self.drag_offset.1).clamp(38,max_y);
            w.bounds.x=nx;w.bounds.y=ny;return DesktopAction::Redraw;
        }
        let target=self.hit_test(x,y);
        if target!=self.hovered {self.hovered=target;DesktopAction::Redraw}else{DesktopAction::None}
    }
    pub fn pointer_up(&mut self)->DesktopAction {
        let dragged=self.dragging.take().is_some();
        let resized=self.resizing.take().is_some();
        if dragged {
            if let Some(i)=self.focused {
                let (sw,sh)=self.screen;let r=self.windows[i].bounds;
                // The pointer is tracked relative to the dragged titlebar.
                // Dropping over one of the four top-right workspace chips
                // moves the window and follows it to the destination.
                let (pointer_x,pointer_y)=self.pointer;
                let workspace_left=sw.saturating_sub(220);
                if pointer_y<38 && pointer_x>=workspace_left && pointer_x<workspace_left+192 {
                    let target=((pointer_x-workspace_left)/48).min(3) as u8;
                    if target!=self.workspace {
                        let _=self.move_focused_to_workspace(target);
                        let _=self.switch_workspace(target);
                    }
                    return DesktopAction::Redraw;
                }
                if r.x<=18 {
                    // Keep the geometry captured at drag start (or the
                    // restored/repositioned geometry for a maximized drag).
                    self.windows[i].bounds=Rect{x:8,y:46,width:(sw/2).saturating_sub(12),height:sh.saturating_sub(116)};
                    self.windows[i].maximized=true;
                } else if r.x+r.width>=sw.saturating_sub(18) {
                    self.windows[i].bounds=Rect{x:sw/2+4,y:46,width:sw.saturating_sub(sw/2+12),height:sh.saturating_sub(116)};
                    self.windows[i].maximized=true;
                } else if r.y<=40 {
                    self.windows[i].restore_bounds=r;
                    self.windows[i].bounds=Rect{x:8,y:46,width:sw.saturating_sub(16),height:sh.saturating_sub(116)};
                    self.windows[i].maximized=true;
                }
            }
        }
        if dragged||resized{DesktopAction::Redraw}else{DesktopAction::None}
    }
    pub fn key(&mut self,key:u8)->DesktopAction {
        match key.to_ascii_lowercase() {
            b'1'=>self.switch_workspace(0),b'2'=>self.switch_workspace(1),
            b'3'=>self.switch_workspace(2),b'4'=>self.switch_workspace(3),
            b'l'=>{self.launcher_open=!self.launcher_open;self.launcher_query_len=0;DesktopAction::Redraw},
            b't'=>self.open(App::Terminal),b'f'=>self.open(App::Files),
            b'b'=>self.open(App::Browser),b's'=>self.open(App::Settings),
            b'm'=>self.open(App::Monitor),b'x'=>self.close_focused(),
            b'z'=>self.toggle_maximize(),b'h'=>{self.launcher_open=false;DesktopAction::Redraw},
            b'g'=>self.toggle_layout(),b'v'=>self.cycle_theme(),
            _=>DesktopAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test] fn context_menu_keyboard_navigation_wraps_and_highlights_selection() {
        let mut d=Desktop::new(1280,800);
        d.open_context_menu(400,300);
        assert_eq!(d.context_menu_selection(),0);
        assert_eq!(d.context_menu_key(0x48),DesktopAction::Redraw);
        assert_eq!(d.context_menu_selection(),5);
        assert_eq!(d.hovered(),Some(HoverTarget::ContextMenuItem(5)));
        assert_eq!(d.context_menu_key(0x50),DesktopAction::Redraw);
        assert_eq!(d.context_menu_selection(),0);
    }

    #[test] fn context_menu_enter_activates_selected_action_and_escape_dismisses() {
        let mut d=Desktop::new(1280,800);
        d.open_context_menu(400,300);
        d.context_menu_key(0x50);
        assert_eq!(d.context_menu_key(0x1c),DesktopAction::Launch(App::Files));
        assert!(d.context_menu().is_none());
        let mut d=Desktop::new(1280,800);
        d.open_context_menu(400,300);
        assert_eq!(d.context_menu_key(0x01),DesktopAction::Redraw);
        assert!(d.context_menu().is_none());
        assert!(d.windows().is_empty());
    }

    #[test] fn keyboard_workspace_cycle_wraps_in_both_directions() {
        let mut d=Desktop::new(1280,800);
        assert_eq!(d.cycle_workspace(-1),DesktopAction::WorkspaceChanged(3));
        assert_eq!(d.workspace(),3);
        assert_eq!(d.cycle_workspace(1),DesktopAction::WorkspaceChanged(0));
        assert_eq!(d.workspace(),0);
        assert_eq!(d.cycle_workspace(0),DesktopAction::None);
    }

    #[test] fn wheel_over_workspace_strip_switches_in_both_directions() {
        let mut d=Desktop::new(1280,800);
        let x=1280-220+24;
        assert_eq!(d.scroll_at(x,20,-1),DesktopAction::WorkspaceChanged(1));
        assert_eq!(d.workspace(),1);
        assert_eq!(d.scroll_at(x,20,1),DesktopAction::WorkspaceChanged(0));
        assert_eq!(d.workspace(),0);
        assert_eq!(d.scroll_at(x,20,1),DesktopAction::None);
    }

    #[test] fn wheel_over_taskbar_cycles_visible_window_focus() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open(App::Files);
        assert_eq!(d.windows()[d.focused_index().unwrap()].app,App::Files);
        assert_eq!(d.scroll_at(640,780,1),DesktopAction::Redraw);
        assert_eq!(d.windows()[d.focused_index().unwrap()].app,App::Terminal);
        assert_eq!(d.scroll_at(640,780,-1),DesktopAction::Redraw);
        assert_eq!(d.windows()[d.focused_index().unwrap()].app,App::Files);
    }

    #[test] fn wheel_elsewhere_does_not_change_desktop_state() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        assert_eq!(d.scroll_at(640,400,1),DesktopAction::None);
        assert_eq!(d.workspace(),0);
        assert_eq!(d.focused_index(),Some(0));
    }

    #[test] fn dragging_window_to_workspace_chip_moves_and_switches_workspace() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        let original=d.windows()[0].bounds;
        assert_eq!(d.pointer_down(original.x+40,original.y+12),DesktopAction::Redraw);
        let target_x=1280-220+2*48+24;
        assert_eq!(d.pointer_move(target_x,10),DesktopAction::Redraw);
        assert_eq!(d.pointer_up(),DesktopAction::Redraw);
        assert_eq!(d.workspace(),2);
        assert_eq!(d.windows()[0].workspace,2);
        assert!(d.windows()[0].visible);
        assert_eq!(d.focused_index(),Some(0));
    }

    #[test] fn outside_click_dismisses_quick_settings_without_clicking_through() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.toggle_quick_settings();
        assert_eq!(d.pointer_down(640,400),DesktopAction::Redraw);
        assert!(!d.quick_settings_open());
        assert_eq!(d.focused_index(),Some(0));
        assert!(d.windows()[0].visible);
    }
    #[test] fn outside_click_dismisses_context_menu_without_clicking_through() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open_context_menu(300,240);
        assert_eq!(d.pointer_down(640,400),DesktopAction::Redraw);
        assert_eq!(d.context_menu(),None);
        assert_eq!(d.focused_index(),Some(0));
        assert!(d.windows()[0].visible);
    }
    #[test] fn opening_quick_settings_clears_launcher_search() {
        let mut d=Desktop::new(1280,800);
        d.key(b'l');
        d.launcher_key(b'f');
        d.toggle_quick_settings();
        assert!(!d.launcher_open());
        assert_eq!(d.launcher_query(),"");
    }
    #[test] fn quick_settings_trigger_closes_an_open_panel() {
        let mut d=Desktop::new(1280,800);
        d.toggle_quick_settings();
        assert_eq!(d.pointer_down(80,20),DesktopAction::Redraw);
        assert!(!d.quick_settings_open());
    }
    #[test] fn quick_settings_button_opens_and_theme_action_cycles() {
        let mut d=Desktop::new(1280,800);
        assert_eq!(d.pointer_down(80,20),DesktopAction::Redraw);
        assert!(d.quick_settings_open());
        assert_eq!(d.pointer_move(80,110),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::QuickSettingsItem(0)));
        assert_eq!(d.pointer_down(80,110),DesktopAction::Redraw);
        assert_eq!(d.theme(),ThemeId::Nord);
        assert!(!d.quick_settings_open());
    }
    #[test] fn quick_settings_can_launch_system_monitor() {
        let mut d=Desktop::new(1280,800);
        d.toggle_quick_settings();
        assert_eq!(d.pointer_down(90,94+3*38+8),DesktopAction::Launch(App::Monitor));
        assert_eq!(d.windows()[0].app,App::Monitor);
        assert!(!d.quick_settings_open());
    }
    #[test] fn quick_settings_keyboard_navigation_wraps_and_highlights() {
        let mut d=Desktop::new(1280,800);
        d.toggle_quick_settings();
        assert_eq!(d.quick_settings_selection(),0);
        assert_eq!(d.quick_settings_key(0x48),DesktopAction::Redraw);
        assert_eq!(d.quick_settings_selection(),5);
        assert_eq!(d.hovered(),Some(HoverTarget::QuickSettingsItem(5)));
        assert_eq!(d.quick_settings_key(0x50),DesktopAction::Redraw);
        assert_eq!(d.quick_settings_selection(),0);
        assert_eq!(d.quick_settings_key(0x50),DesktopAction::Redraw);
        assert_eq!(d.quick_settings_selection(),1);
    }
    #[test] fn quick_settings_enter_activates_selected_action() {
        let mut d=Desktop::new(1280,800);
        d.toggle_quick_settings();
        d.quick_settings_key(0x50);
        assert_eq!(d.quick_settings_key(0x1c),DesktopAction::Redraw);
        assert_eq!(d.layout(),LayoutMode::Floating);
        assert!(!d.quick_settings_open());
    }
    #[test] fn quick_settings_minimize_all_hides_only_active_workspace_windows() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open(App::Files);
        d.switch_workspace(1);
        d.open(App::Browser);
        d.switch_workspace(0);
        d.toggle_quick_settings();
        for _ in 0..5 { d.quick_settings_key(0x50); }
        assert_eq!(d.quick_settings_selection(),5);
        assert_eq!(d.quick_settings_key(0x1c),DesktopAction::Redraw);
        assert!(d.windows().iter().filter(|w|w.workspace==0).all(|w|!w.visible));
        assert!(d.windows().iter().filter(|w|w.workspace==1).all(|w|w.visible));
        assert_eq!(d.focused_index(),None);
    }

    #[test] fn quick_settings_escape_closes_without_action() {
        let mut d=Desktop::new(1280,800);
        d.toggle_quick_settings();
        assert_eq!(d.quick_settings_key(0x01),DesktopAction::Redraw);
        assert!(!d.quick_settings_open());
        assert_eq!(d.theme(),ThemeId::Midnight);
    }
    #[test] fn right_click_context_menu_opens_and_launches_an_app() {
        let mut d=Desktop::new(1280,800);
        assert_eq!(d.open_context_menu(300,240),DesktopAction::Redraw);
        assert_eq!(d.context_menu(),Some((300,240)));
        assert_eq!(d.pointer_move(320,240+38+8),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::ContextMenuItem(0)));
        assert_eq!(d.pointer_down(320,240+38+8),DesktopAction::Launch(App::Terminal));
        assert_eq!(d.context_menu(),None);
        assert_eq!(d.windows()[0].app,App::Terminal);
    }
    #[test] fn opening_context_menu_dismisses_quick_settings() {
        let mut d=Desktop::new(1280,800);
        d.toggle_quick_settings();
        assert!(d.quick_settings_open());
        assert_eq!(d.open_context_menu(300,240),DesktopAction::Redraw);
        assert!(!d.quick_settings_open());
        assert_eq!(d.context_menu(),Some((300,240)));
        assert_eq!(d.pointer_move(320,240+38+8),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::ContextMenuItem(0)));
    }
    #[test] fn opening_context_menu_dismisses_launcher_and_clears_search() {
        let mut d=Desktop::new(1280,800);
        d.key(b'l');
        d.launcher_key(b'f');
        assert_eq!(d.launcher_query(),"f");
        d.open_context_menu(300,240);
        assert!(!d.launcher_open());
        assert_eq!(d.launcher_query(),"");
        assert_eq!(d.context_menu(),Some((300,240)));
    }
    #[test] fn context_menu_clamps_to_screen_and_toggles_layout() {
        let mut d=Desktop::new(640,480);
        d.open_context_menu(630,470);
        assert_eq!(d.context_menu(),Some((424,220)));
        assert_eq!(d.pointer_down(440,220+38+5*34+8),DesktopAction::Redraw);
        assert_eq!(d.layout(),LayoutMode::Floating);
    }

    #[test] fn titlebar_minimize_button_hides_window_and_dock_restores_it() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        let r=d.windows()[0].bounds;
        assert_eq!(d.pointer_move(r.x+r.width-86,r.y+16),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::WindowMinimize(App::Terminal)));
        assert_eq!(d.pointer_down(r.x+r.width-86,r.y+16),DesktopAction::Redraw);
        assert!(!d.windows()[0].visible);
        assert_eq!(d.open(App::Terminal),DesktopAction::Redraw);
        assert!(d.windows()[0].visible);
    }
    #[test] fn titlebar_maximize_button_toggles_and_restores_geometry() {
        let mut d=Desktop::new(1280,800);
        d.toggle_layout();
        d.open(App::Terminal);
        let original=d.windows()[0].bounds;
        let r=original;
        assert_eq!(d.pointer_move(r.x+r.width-60,r.y+16),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::WindowMaximize(App::Terminal)));
        assert_eq!(d.pointer_down(r.x+r.width-60,r.y+16),DesktopAction::Redraw);
        assert!(d.windows()[0].maximized);
        let maximized=d.windows()[0].bounds;
        assert_eq!(d.pointer_down(maximized.x+maximized.width-60,maximized.y+16),DesktopAction::Redraw);
        assert!(!d.windows()[0].maximized);
        assert_eq!(d.windows()[0].bounds,original);
    }
    #[test] fn titlebar_close_button_closes_only_the_clicked_window() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open(App::Files);
        let r=d.windows()[1].bounds;
        assert_eq!(d.pointer_move(r.x+r.width-28,r.y+16),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::WindowClose(App::Files)));
        assert_eq!(d.pointer_down(r.x+r.width-28,r.y+16),DesktopAction::Redraw);
        assert_eq!(d.windows().len(),1);
        assert_eq!(d.windows()[0].app,App::Terminal);
    }

    #[test] fn taskbar_hover_identifies_minimized_window() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.minimize_focused();
        assert_eq!(d.pointer_move(1280/2-220+10,780),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::Taskbar(App::Terminal)));
    }
    #[test] fn taskbar_click_restores_minimized_window() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.minimize_focused();
        assert_eq!(d.pointer_down(1280/2-220+10,780),DesktopAction::Redraw);
        assert!(d.windows()[0].visible);
        assert_eq!(d.focused_index(),Some(0));
    }
    #[test] fn taskbar_click_focuses_existing_visible_window() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open(App::Files);
        assert_eq!(d.pointer_down(1280/2-220+10,780),DesktopAction::Redraw);
        assert_eq!(d.focused_index(),Some(1));
        assert_eq!(d.windows()[1].app,App::Terminal);
    }
    #[test] fn dragging_window_to_left_edge_snaps_and_restores_geometry() {
        let mut d=Desktop::new(1280,800);
        d.toggle_layout();
        d.open(App::Terminal);
        let original=d.windows()[0].bounds;
        assert_eq!(d.pointer_down(original.x+140,original.y+16),DesktopAction::Redraw);
        assert_eq!(d.pointer_move(0,original.y+16),DesktopAction::Redraw);
        assert_eq!(d.pointer_up(),DesktopAction::Redraw);
        assert!(d.windows()[0].maximized);
        assert_eq!(d.windows()[0].bounds.x,8);
        assert_eq!(d.restore_focused(),DesktopAction::Redraw);
        assert!(!d.windows()[0].maximized);
        assert_eq!(d.windows()[0].bounds,original);
    }
    #[test] fn dragging_window_to_right_edge_snaps_and_restores_geometry() {
        let mut d=Desktop::new(1280,800);
        d.toggle_layout();
        d.open(App::Terminal);
        let original=d.windows()[0].bounds;
        assert_eq!(d.pointer_down(original.x+140,original.y+16),DesktopAction::Redraw);
        let target_x=1270u64;
        assert_eq!(d.pointer_move(target_x,original.y+16),DesktopAction::Redraw);
        assert_eq!(d.pointer_up(),DesktopAction::Redraw);
        assert!(d.windows()[0].maximized);
        assert!(d.windows()[0].bounds.x>=1280/2);
        assert_eq!(d.restore_focused(),DesktopAction::Redraw);
        assert!(!d.windows()[0].maximized);
        assert_eq!(d.windows()[0].bounds,original);
    }

    #[test] fn dragging_maximized_titlebar_restores_and_moves_window() {
        let mut d=Desktop::new(1280,800);
        d.toggle_layout();
        d.open(App::Terminal);
        let original=d.windows()[0].bounds;
        assert_eq!(d.toggle_maximize(),DesktopAction::Redraw);
        let maximized=d.windows()[0].bounds;
        let start_x=maximized.x+maximized.width/2;
        let start_y=maximized.y+16;
        assert_eq!(d.pointer_down(start_x,start_y),DesktopAction::Redraw);
        assert!(!d.windows()[0].maximized);
        assert_eq!(d.dragging,Some(0));
        assert_eq!(d.windows()[0].bounds.width,original.width);
        assert_eq!(d.windows()[0].bounds.height,original.height);
        assert_eq!(d.pointer_move(700,180),DesktopAction::Redraw);
        assert_eq!(d.pointer_up(),DesktopAction::Redraw);
        assert_ne!(d.windows()[0].bounds,original);
        assert!(!d.windows()[0].maximized);
    }

    #[test] fn opens_and_focuses_windows() {
        let mut d=Desktop::new(1280,800);
        assert_eq!(d.open(App::Terminal),DesktopAction::Launch(App::Terminal));
        assert_eq!(d.open(App::Files),DesktopAction::Launch(App::Files));
        assert_eq!(d.windows().len(),2);
        assert_eq!(d.windows()[1].app,App::Files);
        assert_eq!(d.focused_index(),Some(1));
    }
    #[test] fn opening_existing_app_focuses_instead_of_duplicating() {
        let mut d=Desktop::new(1280,800);d.open(App::Terminal);d.open(App::Files);
        d.open(App::Terminal);assert_eq!(d.windows().len(),2);
        assert_eq!(d.windows()[1].app,App::Terminal);
    }
    #[test] fn close_restores_previous_window_focus() {
        let mut d=Desktop::new(1280,800);d.open(App::Terminal);d.open(App::Files);
        d.close_focused();assert_eq!(d.focused_index(),Some(0));
        assert_eq!(d.windows()[0].app,App::Terminal);
    }
    #[test] fn closing_last_window_on_workspace_does_not_focus_hidden_window() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.switch_workspace(1);
        d.open(App::Files);
        d.close_focused();
        assert_eq!(d.focused_index(),None);
        assert!(!d.windows()[0].focused);
        assert_eq!(d.windows()[0].workspace,0);
    }
    #[test] fn closing_window_restores_focus_to_visible_window_on_same_workspace() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open(App::Files);
        d.close_focused();
        assert_eq!(d.focused_index(),Some(0));
        assert_eq!(d.windows()[0].app,App::Terminal);
        assert!(d.windows()[0].focused);
    }
    #[test] fn workspaces_hide_and_restore_windows() {
        let mut d=Desktop::new(1280,800);d.open(App::Terminal);
        assert_eq!(d.switch_workspace(1),DesktopAction::WorkspaceChanged(1));
        assert_eq!(d.windows()[0].workspace,0);
        d.open(App::Browser);d.switch_workspace(0);
        assert_eq!(d.windows()[0].app,App::Terminal);
    }
    #[test] fn moving_focused_window_to_adjacent_workspace_wraps_and_keeps_current_workspace() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        assert_eq!(d.move_focused_to_adjacent_workspace(-1),DesktopAction::Redraw);
        assert_eq!(d.workspace(),0);
        assert_eq!(d.windows()[0].workspace,3);
        assert_eq!(d.focused_index(),None);
        d.switch_workspace(3);
        d.open(App::Files);
        assert_eq!(d.move_focused_to_adjacent_workspace(1),DesktopAction::Redraw);
        assert_eq!(d.windows()[1].workspace,0);
        assert_eq!(d.workspace(),3);
        assert_eq!(d.focused_index(),Some(0));
    }

    #[test] fn moving_focused_window_to_another_workspace_keeps_current_workspace() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open(App::Files);
        assert_eq!(d.move_focused_to_workspace(2),DesktopAction::Redraw);
        assert_eq!(d.workspace(),0);
        assert_eq!(d.windows()[1].workspace,2);
        assert_eq!(d.windows()[1].app,App::Files);
        assert_eq!(d.focused_index(),Some(0));
        assert!(d.windows()[0].focused);
        assert!(!d.windows()[1].focused);
    }
    #[test] fn moving_last_window_leaves_workspace_without_focus() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        assert_eq!(d.move_focused_to_workspace(3),DesktopAction::Redraw);
        assert_eq!(d.focused_index(),None);
        assert_eq!(d.windows()[0].workspace,3);
    }    #[test] fn moving_window_to_current_workspace_is_a_noop() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        assert_eq!(d.move_focused_to_workspace(0),DesktopAction::None);
        assert_eq!(d.windows()[0].workspace,0);
        assert_eq!(d.focused_index(),Some(0));
    }
    #[test] fn workspace_switch_clears_stale_hover_and_popovers() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open_context_menu(300,240);
        d.hovered=Some(HoverTarget::ContextMenuItem(0));
        assert_eq!(d.switch_workspace(1),DesktopAction::WorkspaceChanged(1));
        assert_eq!(d.hovered(),None);
        assert_eq!(d.context_menu(),None);
        assert!(!d.quick_settings_open());
        assert!(!d.launcher_open());
        assert_eq!(d.launcher_query(),"");
    }
    #[test] fn workspace_switch_restores_topmost_visible_window_focus() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.switch_workspace(1);
        d.open(App::Files);
        d.open(App::Browser);
        d.switch_workspace(0);
        assert_eq!(d.focused_index(),Some(0));
        assert_eq!(d.windows()[0].app,App::Terminal);
        d.switch_workspace(1);
        assert_eq!(d.windows()[2].app,App::Browser);
        assert!(d.windows()[2].focused);
        assert_eq!(d.focused_index(),Some(2));
    }
    #[test] fn workspace_switch_does_not_focus_minimized_windows() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.switch_workspace(1);
        d.open(App::Files);
        d.minimize_focused();
        d.switch_workspace(0);
        d.switch_workspace(1);
        assert_eq!(d.focused_index(),None);
        assert!(!d.windows()[1].focused);
    }
    #[test] fn clicking_workspace_chip_switches_workspace() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        assert_eq!(d.pointer_move(1280-220+48+10,15),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::Workspace(1)));
        assert_eq!(d.pointer_down(1280-220+48+10,15),DesktopAction::WorkspaceChanged(1));
        assert_eq!(d.workspace(),1);
        assert_eq!(d.focused_index(),None);
    }
    #[test] fn titlebar_drag_moves_window() {
        let mut d=Desktop::new(1280,800);d.open(App::Terminal);
        let r=d.windows()[0].bounds;
        d.pointer_down(r.x+100,r.y+12);d.pointer_move(600,300);d.pointer_up();
        assert_ne!(d.windows()[0].bounds.x,r.x);
    }
    #[test] fn launcher_search_field_stays_open_on_pointer_click() {
        let mut d=Desktop::new(1280,800);d.key(b'l');
        d.pointer_down(100,800-360+60);
        assert!(d.launcher_open());
    }
    #[test] fn launcher_mouse_selection_opens_filtered_row() {
        let mut d=Desktop::new(1280,800);d.key(b'l');
        d.launcher_key(b's');d.launcher_key(b'e');d.launcher_key(b't');
        let action=d.pointer_down(60,800-360+92+8);
        assert_eq!(action,DesktopAction::Launch(App::Settings));
        assert_eq!(d.windows()[0].app,App::Settings);
    }
    #[test] fn launcher_search_matches_application_aliases() {
        let mut d=Desktop::new(1280,800);
        assert_eq!(d.key(b'l'),DesktopAction::Redraw);
        for byte in b"file manager" { d.launcher_key(*byte); }
        let (apps,count)=d.launcher_matches();
        assert_eq!(count,1);
        assert_eq!(apps[0],App::Files);

        d.launcher_query_len=0;
        d.launcher_query=[0;32];
        for byte in b"performance" { d.launcher_key(*byte); }
        let (apps,count)=d.launcher_matches();
        assert_eq!(count,1);
        assert_eq!(apps[0],App::Monitor);
    }

    #[test] fn launcher_search_filters_and_launches_browser() {
        let mut d=Desktop::new(1280,800);
        d.key(b'l');
        d.launcher_key(b'b');d.launcher_key(b'r');d.launcher_key(b'o');
        let (apps,count)=d.launcher_matches();
        assert_eq!(count,1);assert_eq!(apps[0],App::Browser);
        assert_eq!(d.launcher_key(10),DesktopAction::Launch(App::Browser));
        assert!(!d.launcher_open());
        assert_eq!(d.windows()[0].app,App::Browser);
    }
    #[test] fn launcher_keyboard_selection_wraps_and_activates() {
        let mut d=Desktop::new(1280,800);
        d.key(b'l');
        assert_eq!(d.launcher_selection(),0);
        assert_eq!(d.launcher_move_selection(1),DesktopAction::Redraw);
        assert_eq!(d.launcher_selection(),1);
        assert_eq!(d.launcher_move_selection(-1),DesktopAction::Redraw);
        assert_eq!(d.launcher_selection(),0);
        assert_eq!(d.launcher_move_selection(-1),DesktopAction::Redraw);
        assert_eq!(d.launcher_selection(),4);
        assert_eq!(d.launcher_activate(),DesktopAction::Launch(App::Monitor));
        assert!(!d.launcher_open());
    }

    #[test] fn launcher_selection_resets_when_search_changes() {
        let mut d=Desktop::new(1280,800);
        d.key(b'l');
        d.launcher_move_selection(3);
        d.launcher_key(b'f');
        assert_eq!(d.launcher_selection(),0);
        assert_eq!(d.launcher_activate(),DesktopAction::Launch(App::Files));
    }

    #[test] fn launcher_empty_search_result_cannot_be_activated() {
        let mut d=Desktop::new(1280,800);
        d.key(b'l');
        d.launcher_key(b'z');
        assert_eq!(d.launcher_activate(),DesktopAction::None);
        assert!(d.launcher_open());
    }

    #[test] fn launcher_search_supports_backspace() {
        let mut d=Desktop::new(1280,800);d.key(b'l');
        d.launcher_key(b'f');d.launcher_key(b'x');d.launcher_key(8);
        assert_eq!(d.launcher_query(),"f");
        let (_,count)=d.launcher_matches();assert_eq!(count,1);
    }
    #[test] fn hover_target_tracks_dock_and_workspace() {
        let mut d=Desktop::new(1280,800);
        assert_eq!(d.pointer_move(1280/2-155+18+15,800-54+13),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::Dock(App::Terminal)));
        assert_eq!(d.pointer_move(1280-220+48+10,15),DesktopAction::Redraw);
        assert_eq!(d.hovered(),Some(HoverTarget::Workspace(1)));
    }
    #[test] fn focus_cycle_moves_between_visible_windows() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);d.open(App::Files);
        assert_eq!(d.windows()[1].app,App::Files);
        d.focus_next();
        assert_eq!(d.windows()[1].app,App::Terminal);
        d.focus_next();
        assert_eq!(d.windows()[1].app,App::Files);
    }
    #[test] fn reverse_focus_cycle_moves_backwards_and_wraps() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);d.open(App::Files);d.open(App::Browser);
        assert_eq!(d.focused_index(),Some(2));
        assert_eq!(d.focus_previous(),DesktopAction::Redraw);
        assert_eq!(d.windows()[d.focused_index().unwrap()].app,App::Files);
        assert_eq!(d.focus_previous(),DesktopAction::Redraw);
        assert_eq!(d.windows()[d.focused_index().unwrap()].app,App::Terminal);
        assert_eq!(d.focus_previous(),DesktopAction::Redraw);
        assert_eq!(d.windows()[d.focused_index().unwrap()].app,App::Browser);
    }
    #[test] fn reverse_focus_cycle_skips_minimized_and_other_workspace_windows() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open(App::Files);
        d.switch_workspace(1);
        d.open(App::Browser);
        d.switch_workspace(0);
        d.minimize_focused();
        assert_eq!(d.focus_previous(),DesktopAction::None);
        assert_eq!(d.windows()[d.focused_index().unwrap()].app,App::Terminal);
    }
    #[test] fn reverse_focus_cycle_without_windows_is_noop() {
        let mut d=Desktop::new(1280,800);
        assert_eq!(d.focus_previous(),DesktopAction::None);
    }

    #[test] fn clicking_focused_dock_icon_routes_to_minimize() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        // Terminal is dock slot zero; click inside its hit target.
        assert_eq!(d.pointer_down(1280/2-166+33,760),DesktopAction::Redraw);
        assert!(!d.windows()[0].visible);
    }
    #[test] fn clicking_another_dock_icon_routes_to_focus() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open(App::Files);
        assert_eq!(d.pointer_down(1280/2-166+33,760),DesktopAction::Redraw);
        assert!(d.windows()[0].visible);
        assert_eq!(d.windows()[1].app,App::Terminal);
        assert_eq!(d.focused_index(),Some(1));
    }
    #[test] fn clicking_focused_dock_app_minimizes_it() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        assert_eq!(d.activate_from_dock(App::Terminal),DesktopAction::Redraw);
        assert!(!d.windows()[0].visible);
        assert_eq!(d.focused_index(),None);
    }
    #[test] fn clicking_other_dock_app_focuses_without_minimizing_current() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.open(App::Files);
        assert_eq!(d.activate_from_dock(App::Terminal),DesktopAction::Redraw);
        assert!(d.windows()[0].visible);
        assert_eq!(d.windows()[1].app,App::Terminal);
        assert_eq!(d.focused_index(),Some(1));
    }
    #[test] fn minimized_window_can_be_restored_from_dock() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        d.minimize_focused();
        assert!(!d.windows()[0].visible);
        assert_eq!(d.open(App::Terminal),DesktopAction::Redraw);
        assert!(d.windows()[0].visible);
    }
    #[test] fn maximize_and_restore_toggle_window_geometry() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);
        let original=Rect{x:173,y:121,width:777,height:511};
        d.windows[0].bounds=original;
        d.toggle_maximize();
        assert!(d.windows()[0].maximized);
        assert_eq!(d.windows()[0].restore_bounds,original);
        d.toggle_maximize();
        assert!(!d.windows()[0].maximized);
        assert_eq!(d.windows()[0].bounds,original);
    }
    #[test] fn restore_geometry_is_clamped_to_small_screen() {
        let mut d=Desktop::new(640,480);
        d.open(App::Terminal);
        d.windows[0].bounds=Rect{x:600,y:400,width:500,height:400};
        d.toggle_maximize();
        d.toggle_maximize();
        let r=d.windows()[0].bounds;
        assert!(r.x+r.width<=640);
        assert!(r.y+r.height<=480-48);
        assert_eq!(r.width,500);
        assert_eq!(r.height,386);
    }
    #[test] fn keyboard_snap_left_and_right_preserves_restore_geometry() {
        let mut d=Desktop::new(1280,800);
        d.toggle_layout();
        d.open(App::Terminal);
        let original=d.windows()[0].bounds;
        assert_eq!(d.snap_focused(false),DesktopAction::Redraw);
        let left=d.windows()[0].bounds;
        assert_eq!(left.x,8);
        assert_eq!(left.width,628);
        assert!(d.windows()[0].maximized);
        assert_eq!(d.restore_focused(),DesktopAction::Redraw);
        assert_eq!(d.windows()[0].bounds,original);
        assert_eq!(d.snap_focused(true),DesktopAction::Redraw);
        let right=d.windows()[0].bounds;
        assert_eq!(right.x,644);
        assert_eq!(right.width,628);
        assert_eq!(d.restore_focused(),DesktopAction::Redraw);
        assert_eq!(d.windows()[0].bounds,original);
    }
    #[test] fn snapping_without_focused_window_is_noop() {
        let mut d=Desktop::new(1280,800);
        assert_eq!(d.snap_focused(false),DesktopAction::None);
    }

    #[test] fn restore_focused_restores_maximized_window_but_ignores_normal_window() {
        let mut d=Desktop::new(1280,800);
        d.toggle_layout();
        d.open(App::Terminal);
        let original=d.windows()[0].bounds;
        assert_eq!(d.restore_focused(),DesktopAction::None);
        assert_eq!(d.toggle_maximize(),DesktopAction::Redraw);
        assert!(d.windows()[0].maximized);
        assert_eq!(d.restore_focused(),DesktopAction::Redraw);
        assert!(!d.windows()[0].maximized);
        assert_eq!(d.windows()[0].bounds,original);
    }

    #[test] fn top_edge_snap_remembers_geometry_for_restore() {
        let mut d=Desktop::new(1280,800);
        d.toggle_layout();
        d.open(App::Terminal);
        d.windows[0].bounds=Rect{x:200,y:160,width:640,height:420};
        d.pointer_down(300,172);
        d.pointer_move(600,39);
        d.pointer_up();
        assert!(d.windows()[0].maximized);
        let snapped_restore=d.windows()[0].restore_bounds;
        assert_eq!(snapped_restore.x,500);
        d.toggle_maximize();
        assert_eq!(d.windows()[0].bounds,snapped_restore);
    }
    #[test] fn settings_window_changes_theme_from_pointer_click() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Settings);
        assert_eq!(d.theme(),ThemeId::Midnight);
        d.pointer_down(100,46+110);
        assert_eq!(d.theme(),ThemeId::Midnight);
        d.pointer_down(100,46+100+54+10);
        assert_eq!(d.theme(),ThemeId::Nord);
        d.pointer_down(100,46+100+3*54+10);
        assert_eq!(d.layout(),LayoutMode::Floating);
    }
    #[test] fn desktop_settings_round_trip_all_theme_and_layout_values() {
        for theme in [ThemeId::Midnight, ThemeId::Nord, ThemeId::Light] {
            for layout in [LayoutMode::Tiling, LayoutMode::Floating] {
                let settings = DesktopSettings { theme, layout };
                assert_eq!(DesktopSettings::decode(&settings.encode()), Ok(settings));
            }
        }
    }
    #[test] fn desktop_settings_reject_corrupt_or_unknown_data() {
        let valid = DesktopSettings::defaults().encode();
        assert_eq!(DesktopSettings::decode(&valid[..9]), Err("invalid settings length"));
        let mut bad = valid; bad[0] ^= 1;
        assert_eq!(DesktopSettings::decode(&bad), Err("invalid settings signature"));
        let mut bad = valid; bad[4] = 99;
        assert_eq!(DesktopSettings::decode(&bad), Err("unsupported settings version"));
        let mut bad = valid; bad[5] = 99;
        let sum = DesktopSettings::checksum(&bad[..8]);
        bad[8] = sum as u8; bad[9] = (sum >> 8) as u8;
        assert_eq!(DesktopSettings::decode(&bad), Err("invalid settings theme"));
        let mut bad = valid; bad[9] ^= 0xff;
        assert_eq!(DesktopSettings::decode(&bad), Err("settings checksum mismatch"));
    }
    #[test] fn applying_desktop_settings_updates_theme_and_layout() {
        let mut d = Desktop::new(1280, 800);
        d.open(App::Terminal);
        let settings = DesktopSettings { theme: ThemeId::Nord, layout: LayoutMode::Floating };
        assert_eq!(d.apply_settings(settings), DesktopAction::Redraw);
        assert_eq!(d.settings(), settings);
        assert_eq!(d.apply_settings(settings), DesktopAction::None);
    }

    #[test] fn theme_cycle_visits_all_palettes() {
        let mut d=Desktop::new(1280,800);
        assert_eq!(d.theme(),ThemeId::Midnight);
        d.cycle_theme();assert_eq!(d.theme(),ThemeId::Nord);
        d.cycle_theme();assert_eq!(d.theme(),ThemeId::Light);
        d.cycle_theme();assert_eq!(d.theme(),ThemeId::Midnight);
    }
    #[test] fn focused_window_becomes_tiling_master() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);d.open(App::Files);
        d.open(App::Terminal);
        let focused=d.windows()[1].bounds;
        let other=d.windows()[0].bounds;
        assert!(focused.x<other.x);
    }
    #[test] fn tiling_layout_reflows_windows() {
        let mut d=Desktop::new(1280,800);
        d.open(App::Terminal);d.open(App::Files);
        assert_eq!(d.layout(),LayoutMode::Tiling);
        let a=d.windows()[0].bounds;let b=d.windows()[1].bounds;
        assert!(a.x+a.width<=b.x || b.x+b.width<=a.x);
        d.toggle_layout();
        assert_eq!(d.layout(),LayoutMode::Floating);
        d.toggle_layout();
        assert_eq!(d.layout(),LayoutMode::Tiling);
    }
    #[test] fn bottom_right_corner_resizes_window() {
        let mut d=Desktop::new(1280,800);d.open(App::Terminal);
        let r=d.windows()[0].bounds;
        d.pointer_down(r.x+r.width-4,r.y+r.height-4);
        d.pointer_move(r.x+r.width+80,r.y+r.height+60);
        d.pointer_up();
        assert!(d.windows()[0].bounds.width>r.width);
        assert!(d.windows()[0].bounds.height>r.height);
    }
    #[test] fn launcher_opens_selected_application() {
        let mut d=Desktop::new(1280,800);d.key(b'l');
        assert!(d.launcher_open());
        assert_eq!(d.pointer_down(150,800-360+92+10),DesktopAction::Launch(App::Terminal));
    }
}