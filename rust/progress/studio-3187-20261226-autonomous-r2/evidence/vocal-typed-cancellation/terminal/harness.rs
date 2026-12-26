#![allow(dead_code)]
use pianino_neon::acapella::{
    audio::{Timeline, VocalRead, analysis::ScanProgress, fault::{Fault, FaultLog, Faults}, output::VocalOutput, prefetch::PrefetchedVocal},
    commands::{CommandGate, ControlPhase},
    continuous_cue::ContinuousCue,
    input::{Edge, InputBackend, Ledger},
    launch::{Config, Stage},
    manual_sync::ChordKeys,
    operation::OperationError,
    performance::{Clock, Performance, StartTiming, VocalPort},
    receipt::EndReason,
    scheduler::TimingStats,
    voice_key::{PhysicalKey, VoiceKey},
};
use pianino_assist::majestic::{Key, Layout};
use pianino_output::{Sink, StartGate, State};
use std::{
    cell::Cell, panic::{AssertUnwindSafe, catch_unwind}, rc::Rc,
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}, mpsc},
    thread, time::{Duration, Instant},
};
const RETRY: Duration = Duration::from_millis(1);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(30);
const INPUT_OWNER_LOST: &str = "fixture input owner unavailable";
struct CancelHandle;
impl CancelHandle { fn cancel(&self) {} }
struct StartFailure { cleanup_confirmed: bool, message: String }
struct TargetFixture;
impl TargetFixture { fn cleanup_unavailable(&self) -> bool { false } }
include!("guarded.rs");
include!("control.rs");
include!("terminal.rs");

const BLOCK: usize = 4096;
const RING: u64 = (8 * BLOCK) as u64;
const FIRST_READ_FAULT: &str = "actual decoder read fault before finalization";
const PRIOR_OWNER_FAULT: &str = "first returned owner fault";
type Events = Arc<Mutex<Vec<String>>>;
fn event(events: &Events, text: impl Into<String>) { events.lock().unwrap().push(text.into()); }
#[derive(Clone)]
struct Input {
    events: Events,
    held: Arc<Mutex<Vec<PhysicalKey>>>,
    up: Arc<Mutex<Option<mpsc::Sender<()>>>>,
}
impl InputBackend for Input {
    fn target_current(&self) -> bool { true }
    fn already_down(&self, key: PhysicalKey) -> Result<bool, String> { Ok(self.held.lock().unwrap().contains(&key)) }
    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        event(&self.events, format!("{:02x}:{edge:?}",key.0));
        let mut held=self.held.lock().unwrap();
        match edge {
            Edge::Down => held.push(key),
            Edge::Up => { held.retain(|&old|old!=key); if key==PhysicalKey(0x42) { if let Some(up)=self.up.lock().unwrap().take(){ let _=up.send(()); } } }
        }
        Ok(())
    }
}
#[derive(Clone)]
struct TestClock(Rc<Cell<u64>>);
impl Clock for TestClock { fn now_ms(&self)->u64 {self.0.get()} }
struct TestSink { events: Events, padding: Arc<AtomicUsize>, resets: Arc<AtomicUsize> }
impl Sink for TestSink {
    fn capacity(&self)->usize {4096}
    fn padding(&self)->Result<usize,String>{Ok(self.padding.load(Ordering::Acquire))}
    fn submit(&mut self, pcm:&[i16])->Result<(),String>{self.padding.fetch_add(pcm.len(),Ordering::AcqRel);Ok(())}
    fn start(&mut self)->Result<(),String>{event(&self.events,"audio:start");Ok(())}
    fn pause(&mut self)->Result<(),String>{event(&self.events,"audio:pause");Ok(())}
    fn reset(&mut self)->Result<(),String>{event(&self.events,"audio:reset");self.padding.store(0,Ordering::Release);self.resets.fetch_add(1,Ordering::AcqRel);Ok(())}
}
#[derive(Clone,Copy,Debug)]
enum Scenario { FaultBeforeStop, FaultAfterCleanup, CancelAfterCleanup, PriorOwnerFault }
struct Reader {
    scenario: Scenario, events: Events, entered: mpsc::Sender<()>, release: mpsc::Receiver<()>,
    dropped: Option<mpsc::Sender<()>>, returned: Arc<AtomicBool>,
}
impl VocalRead for Reader {
    fn frames(&self)->u64 {RING + 3*BLOCK as u64}
    fn read_at(&mut self,start:u64,dst:&mut[i16],stop:&AtomicBool)->Result<usize,String>{self.read_at_typed(start,dst,stop).map_err(Into::into)}
    fn read_at_typed(&mut self,start:u64,dst:&mut[i16],_:&AtomicBool)->Result<usize,pianino_output::OperationError>{
        if start>=RING {
            event(&self.events,"read:entered");self.entered.send(()).unwrap();
            self.release.recv_timeout(Duration::from_secs(3)).unwrap();
            self.returned.store(true,Ordering::Release);
            if matches!(self.scenario,Scenario::CancelAfterCleanup){
                event(&self.events,"read:Cancelled");return Err(pianino_output::OperationError::Cancelled);
            }
            event(&self.events,"read:Fault");return Err(pianino_output::OperationError::Fault(FIRST_READ_FAULT.into()));
        }
        dst.fill(17);Ok(dst.len())
    }
}
impl Drop for Reader {
    fn drop(&mut self){event(&self.events,"reader:drop"); if let Some(tx)=self.dropped.take(){let _=tx.send(());}}
}

fn scenario(kind:Scenario)->(Result<(),String>,EndReason,Snapshot,Faults,Vec<String>){
    let events=Arc::new(Mutex::new(Vec::new()));
    let (entered_tx,entered_rx)=mpsc::channel();
    let (release_tx,release_rx)=mpsc::channel();
    let (dropped_tx,dropped_rx)=mpsc::channel();
    let (up_tx,up_rx)=mpsc::channel();
    let returned=Arc::new(AtomicBool::new(false));
    let faults=FaultLog::default();
    let gate=Arc::new(StartGate::new());let session=gate.request();
    let cancel=Arc::new(AtomicBool::new(false));
    let read_events=events.clone();let read_returned=returned.clone();
    let source=PrefetchedVocal::prepare_with_faults(move |_|Ok(Reader{
        scenario:kind,events:read_events,entered:entered_tx,release:release_rx,dropped:Some(dropped_tx),returned:read_returned,
    }),&cancel,faults.clone()).unwrap();
    let timeline=Timeline::new(RING+3*BLOCK as u64,RING+3*BLOCK as u64,0).unwrap();
    let padding=Arc::new(AtomicUsize::new(0));let resets=Arc::new(AtomicUsize::new(0));
    let audio=VocalOutput::prepare_with_faults(source,timeline,TestSink{events:events.clone(),padding:padding.clone(),resets:resets.clone()},None,gate.clone(),session,cancel.clone(),faults.clone()).unwrap();
    let voice=VoiceKey::validate(PhysicalKey(0x42),PhysicalKey(0x12),&[]).unwrap();
    let config=Config{voice,interaction:PhysicalKey(0x12),automatic_interaction:true,seating_ms:250};
    let input=Input{events:events.clone(),held:Arc::new(Mutex::new(Vec::new())),up:Arc::new(Mutex::new(Some(up_tx)))};
    let mut layout:Layout=[None;128];layout[60]=Some(Key{code:0x1e,shift:false});
    let keys=Ledger::new(input.clone(),session,voice,config.interaction,true,&layout,&[]).unwrap();
    let clock=TestClock(Rc::new(Cell::new(0)));
    let mut performance=Performance::new(keys,audio,clock.clone(),config).unwrap();
    performance.install_manual_continuous().unwrap();
    performance.start(true).unwrap();
    for time in [1000,1030,1300]{clock.0.set(time);performance.poll().unwrap();}
    assert_eq!(performance.stage(),Stage::Playing);
    assert!(performance.voice_held());
    for _ in 0..12 {
        padding.store(0, Ordering::Release);
        performance.poll().unwrap();
        thread::yield_now();
    }
    entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let control=Control{gate,cancel,commands:CommandGate::new().unwrap(),input_cancel:Mutex::new(None),failure:Mutex::new(None),parent_clean:AtomicBool::new(false),input_clean:AtomicBool::new(true),snapshot:Mutex::new(Snapshot::default()),scan:Arc::new(ScanProgress::default())};
    let release_thread=if matches!(kind,Scenario::FaultBeforeStop){
        release_tx.send(()).unwrap();dropped_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(returned.load(Ordering::Acquire));assert!(faults.snapshot().contains(Fault::Decoder));None
    }else{
        Some(thread::spawn(move||{up_rx.recv_timeout(Duration::from_secs(3)).unwrap();release_tx.send(()).unwrap();}))
    };
    event(&events,"owner:Stop");control.stop();
    let reason=Cell::new(EndReason::TransportFailure);
    let result=if matches!(kind,Scenario::PriorOwnerFault){Err(OperationError::Fault(PRIOR_OWNER_FAULT.into()))}else{control.check_generation(session)};
    let snapshot=Snapshot{phase:Phase::Running(Stage::Playing),duration:timeline.duration(),cleanup_confirmed:false,..Snapshot::default()};
    let result=terminal(performance,&control,&reason,snapshot,&TargetFixture,session,result);
    if let Some(thread)=release_thread{thread.join().unwrap();}
    // Same post-run merge as live::Job::start, after Performance's actual Drop/join.
    let mut snapshot=control.read();snapshot.audio_faults=snapshot.audio_faults.union(faults.snapshot());
    event(&events,"owner:returned");
    assert!(returned.load(Ordering::Acquire));assert_eq!(padding.load(Ordering::Acquire),0);assert!(resets.load(Ordering::Acquire)>0);
    assert!(input.held.lock().unwrap().is_empty());assert!(snapshot.cleanup_confirmed);assert!(!snapshot.voice_held);
    let events=events.lock().unwrap().clone();
    println!("SCENARIO {kind:?}: result={result:?}; reason={:?}; cleanup={}; error={:?}; audio_faults={:?}; events={events:?}",reason.get(),snapshot.cleanup_confirmed,snapshot.error,snapshot.audio_faults);
    (result,reason.get(),snapshot,faults.snapshot(),events)
}
#[test]
fn returned_decoder_fault_before_stop_must_reach_final_owner_outcome(){
    let(result,_,_,faults,_)=scenario(Scenario::FaultBeforeStop);assert!(faults.contains(Fault::Decoder));assert_eq!(result,Err(FIRST_READ_FAULT.into()));
}
#[test]
fn inflight_decoder_fault_joined_after_cleanup_must_reach_final_owner_outcome(){
    let(result,_,_,faults,events)=scenario(Scenario::FaultAfterCleanup);assert!(faults.contains(Fault::Decoder));
    assert!(events.iter().position(|e|e=="42:Up").unwrap()<events.iter().position(|e|e=="read:Fault").unwrap());assert_eq!(result,Err(FIRST_READ_FAULT.into()));
}
#[test]
fn actual_cancelled_read_remains_normal_with_acknowledged_cleanup(){
    let(result,reason,_,faults,_)=scenario(Scenario::CancelAfterCleanup);assert_eq!(result,Ok(()));assert_eq!(reason,EndReason::Cancelled);assert!(faults.is_empty());
}
#[test]
fn prior_owner_fault_remains_primary_after_late_decoder_fault(){
    let(result,_,_,faults,_)=scenario(Scenario::PriorOwnerFault);assert!(faults.contains(Fault::Decoder));assert_eq!(result,Err(PRIOR_OWNER_FAULT.into()));
}
