from pathlib import Path
import subprocess, sys
ROOT = Path(sys.argv[1]).resolve()
OUT = Path(sys.argv[2]).resolve()
MODE = sys.argv[3]
BASE = '241ce7a0298156dbc96428e69f8df3b418fa1207'
PATH = 'rust/crates/neon/src/win/catalog/downloads.rs'
current = (ROOT / PATH).read_text()
source = subprocess.check_output(['git', 'show', BASE + ':' + PATH], cwd=ROOT, text=True) if MODE == 'red' else current

def function(source, name):
    begin = source.index(name)
    start = source.index('{', begin)
    depth = 1
    end = start + 1
    while depth:
        if source[end] == '{': depth += 1
        elif source[end] == '}': depth -= 1
        end += 1
    return source[begin:end]

selection = (ROOT / 'rust/crates/neon/src/catalog_download/selection.rs').read_text().split('#[cfg(test)]')[0]
selection = '\n'.join(line for line in selection.splitlines() if not line.startswith('//!'))
pre = r"""#![allow(dead_code)]
use std::sync::Arc;
mod catalog_queue {
 #[derive(Clone,Debug,Default)] pub enum State {#[default] Waiting,Complete}
 #[derive(Clone,Debug,Default)] pub struct Job {pub id:String,pub title:Option<String>,pub state:State}
}
mod catalog_download {
 use super::*;
 #[derive(Clone,Debug)] pub struct EnqueueOutcome {pub request:u64,pub accepted:bool,pub message:String}
 #[derive(Clone,Default)] pub struct View {pub revision:u64,pub commands_pending:bool,pub library_revision:u64,pub message:String,pub error:bool,pub jobs:Arc<[catalog_queue::Job]>,pub last_enqueue:Option<EnqueueOutcome>,pub available:bool,pub library_available:bool}
 pub(crate) mod selection { SELECTION }
}
use catalog_download::{View,selection::{Position,same_order}};
use catalog_queue::Job;
#[derive(Clone,Copy)] enum SourceId {OnlineSequencer}
mod domain {#[derive(Clone)] pub struct Item {pub id:String} impl Item {pub fn new(_:super::SourceId,id:&str,_:&str)->Result<Self,String>{Ok(Self{id:id.into()})}}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)] enum Hit {Row(usize),Tab(u8),Search,QueueCancel,MaterialBack,QueueConfirm,QueueStart}
#[derive(Clone)] struct Draft {item:domain::Item,destination:Option<u64>,request:Option<u64>}
#[derive(Default)] struct Material {open:bool}
struct Panel {downloads:Arc<View>,row:usize,top:usize,tab:u8,queue_draft:Option<Draft>,note:String,error:bool,focus:Hit,pressed:Option<Hit>,material:Material,surrogate:Option<u16>,select_all:bool}
impl Panel {
 fn new(_:bool,_:Option<std::path::PathBuf>)->Self {Self{downloads:Arc::new(View::default()),row:0,top:0,tab:0,queue_draft:None,note:String::new(),error:false,focus:Hit::Search,pressed:None,material:Material::default(),surrogate:None,select_all:false}}
 fn rows(&self)->usize{self.downloads.jobs.len()}
 fn jobs(&self)->Arc<[Job]>{self.downloads.jobs.clone()}
 fn message(&mut self,text:impl Into<String>,error:bool){self.note=text.into();self.error=error;}
 fn cancel(&mut self){}
 fn restore_position(&mut self){self.row=0;self.top=0;}
 CHANGE_TAB
}
""".replace('SELECTION',selection)
# This is the actual production navigation method. No searches or worker
# resources exist in the tested Panel, so cancel/restore_position are inert.
catalog = (ROOT / 'rust/crates/neon/src/win/catalog.rs').read_text()
pre = pre.replace('CHANGE_TAB', function(catalog, 'fn change_tab('))
body = function(source, 'pub(super) fn accept_draft_result(').replace('pub(super) fn ', 'fn ', 1)
if MODE == 'red':
    pre += r"""
type Handle=usize;
struct Runner(Arc<View>); impl Runner {fn set_blocked(&self,_:bool){} fn view(&self)->Arc<View>{self.0.clone()}}
struct Music {message:String}
struct App {catalog_download:Option<Runner>,catalog:Option<Panel>,catalog_library_revision:u64,music:Option<Music>}
fn blocked(_: &App)->bool{false}
mod pianino_neon {pub mod notifications{pub enum Category{Results} pub struct Event;impl Event{pub fn new(_:Category,_:&str,_:&str)->Self{Self}}}}
mod notice_bridge {pub fn emit(_:super::Handle,_:&mut super::App,_:super::pianino_neon::notifications::Event){}}
"""
    body += function(source, 'fn synchronize(')
    body += r"""
fn accept_view(panel:&mut Panel,view:&Arc<View>)->bool{
 let captured=std::mem::replace(panel,Panel::new(true,None));
 let mut app=App{catalog_download:Some(Runner(view.clone())),catalog:Some(captured),catalog_library_revision:0,music:None};
 let changed=synchronize(0,&mut app);
 *panel=app.catalog.unwrap();
 changed
}
"""
else:
    body += function(source, 'fn accept_view(')
tests=(ROOT/'rust/crates/neon/src/win/catalog/downloads/tests.rs').read_text()
code=pre+body+'\n#[cfg(test)] mod tests {\n'+tests+'\n}\n'
OUT.mkdir(exist_ok=True,parents=True)
rust=OUT/('catalog-'+MODE+'.rs'); rust.write_text(code)
exe=OUT/('catalog-'+MODE)
command=['rustc','--edition=2024','--test',str(rust),'-o',str(exe)]
build=subprocess.run(command,capture_output=True,text=True)
(OUT/('build-'+MODE+'.log')).write_text(build.stdout+build.stderr)
print('source',BASE if MODE=='red' else 'working tree', 'exact handlers and production test bodies; OS/owner/catalog state stubs')
print('build',build.returncode)
if build.returncode: print(build.stderr);sys.exit(build.returncode)
run=subprocess.run([str(exe),'--nocapture'],capture_output=True,text=True)
(OUT/('run-'+MODE+'.log')).write_text(run.stdout+run.stderr)
print(run.stdout+run.stderr)
sys.exit(run.returncode)
