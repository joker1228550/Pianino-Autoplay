use std::cell::Cell;
use std::rc::Rc;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]enum Command { Start, Stop }
#[derive(Default)]struct CommandCursor;
#[derive(Default)]struct State { cancelled: Cell<bool>, focus_lost: Cell<bool> }
struct BrokerInput(Rc<State>);
impl BrokerInput { fn target_current(&self)->bool { !self.0.cancelled.get() && !self.0.focus_lost.get() } }
struct WindowsObserver(Rc<State>);
impl WindowsObserver { fn command(&self,_:&mut CommandCursor)->Result<Option<Command>,String> { self.0.cancelled.set(true); Ok(Some(Command::Start)) } }
fn command(
    observer: &WindowsObserver,
    target: &BrokerInput,
    controls: &mut CommandCursor,
) -> Result<Option<Command>, String> {
    if !target.target_current() {
        return Err("Выбранное игровое окно потеряло фокус до команды Assist.".into());
    }
    let command = observer.command(controls)?;
    if !target.target_current() {
        return Err("Выбранное игровое окно потеряло фокус во время команды Assist.".into());
    }
    Ok(command)
}

#[test] fn drop_between_command_checks_is_not_focus_loss() {
 let state=Rc::new(State::default());
 let observer=WindowsObserver(Rc::clone(&state)); let target=BrokerInput(state);
 let result=command(&observer,&target,&mut CommandCursor);
 assert_eq!(result,Ok(Some(Command::Stop)),"explicit Drop must not claim foreground loss");
}
