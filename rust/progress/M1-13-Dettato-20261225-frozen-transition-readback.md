# V3 actual retained program-transition readback

All five archives from 51664317024 downloaded and checked independently. Native MIDI read with mido (FIFO within each track), exact start/end tick, pitch, drum flag, attack velocity and unchanged drum labels. Per changed event use mutually unique pitch/onset match (50 ms) to the recreated upstream reference, not annotations.

* 1819: 35 labels; GM71→60/70 produces 15 parity gains; GM71→68 produces 13 losses and seven other-label transitions. Annotation and pair partition improve in aggregate.
* 2106: GM40→41 accounts for 26 parity losses, GM40→42 for 12 gains. Annotation onset F1 improves 0.395→0.495, offset 0.295→0.380; upstream parity worsens and split pairs rise 174→574. Earlier journal shorthand "annotation regression" was inaccurate for this case.
* 2382: 61 GM42→41 changes, 59 parity gains, two unmatched. Annotation onset F1 drops 0.516355→0.514019 and offset 0.376168→0.364486; split pairs increase 2350→2750. Upstream parity cannot be used as a truth or promotion gate alone.
* 2303/2416 unchanged; 2416 event-count mismatch retained baseline.

Research-only evidence from exact development artifacts. No new inference, no changed thresholds or production classifier. Next meaningful acoustic experiment must expose which changed notes had strong local tracklet evidence versus the reclassified ambiguous remainder; neither reference-label fitting nor another identical replay is justified.
