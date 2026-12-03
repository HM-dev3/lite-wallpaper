use litewall_core::coverage::Certificate;
use litewall_core::policy::{Generations, PAUSED};
use litewall_core::presenters::{
    Busy, OutputIdentity, OutputRecord, PresenterDispatcher, PresenterIdentity,
};
use litewall_core::producer::{
    AssetRevision, DecodeProfile, ProducerCompatibility, ProducerFanout, ProducerToken,
};
use litewall_core::traits::ResourceIdentity;
use std::collections::HashSet;
use std::sync::Arc;

fn presenter_identity(output: u64, presenter: u64) -> PresenterIdentity {
    PresenterIdentity {
        output: OutputIdentity {
            id: output,
            incarnation: 1,
        },
        presenter,
        adapter: ResourceIdentity {
            id: 1,
            generation: 1,
        },
        producer: ResourceIdentity {
            id: 1,
            generation: 1,
        },
    }
}

struct FakeOwner {
    dispatch: PresenterDispatcher,
    presenters: Vec<(PresenterIdentity, u64)>,
    order: Vec<u64>,
    signaled: HashSet<PresenterIdentity>,
}

impl FakeOwner {
    fn new() -> Self {
        Self {
            dispatch: PresenterDispatcher::new(),
            presenters: Vec::new(),
            order: Vec::new(),
            signaled: HashSet::new(),
        }
    }

    fn add(&mut self, key: PresenterIdentity) {
        self.dispatch.add(key);
        self.presenters.push((key, 0));
    }

    fn publish(&mut self, key: PresenterIdentity, due: i64) {
        let state = self.dispatch.find_mut(key).unwrap();
        state.eligible = true;
        state.pending = true;
        state.due = Some(due);
    }

    fn signal(&mut self, key: PresenterIdentity) {
        self.signaled.insert(key);
    }

    fn service(&mut self, now: i64) -> bool {
        let signaled = &self.signaled;
        let mut probe_calls = Vec::new();
        self.dispatch.probe_due(now, |identity| {
            probe_calls.push(*identity);
            signaled.contains(identity)
        });
        let Some(state) = self.dispatch.next(now) else {
            return false;
        };
        let identity = state.identity;
        state.pending = false;
        state.capacity_ready = false;
        state.capacity_waiting = false;
        state.due = None;
        self.order.push(identity.output.id);
        for (key, presents) in &mut self.presenters {
            if *key == identity {
                *presents += 1;
            }
        }
        true
    }

    fn presents(&self, key: PresenterIdentity) -> u64 {
        self.presenters
            .iter()
            .find(|(candidate, _)| *candidate == key)
            .map(|(_, count)| *count)
            .unwrap_or(0)
    }

    fn remove(&mut self, key: PresenterIdentity) -> bool {
        let state = match self.dispatch.find(key) {
            Some(state) if state.retiring && !state.gpu_pending && !state.flush_pending => state,
            _ => return false,
        };
        let _ = state;
        self.presenters.retain(|(candidate, _)| *candidate != key);
        self.dispatch.erase(key)
    }
}

#[test]
fn blocked_neighbor_never_stalls_survivor() {
    let one = presenter_identity(1, 1);
    let two = presenter_identity(2, 1);
    let mut owner = FakeOwner::new();
    owner.add(one);
    owner.add(two);
    owner.publish(one, 0);
    owner.publish(two, 0);
    owner.signal(two);
    assert!(owner.service(0));
    assert_eq!(owner.presents(one), 0);
    assert_eq!(owner.presents(two), 1);
    assert!(owner.dispatch.find(one).unwrap().capacity_waiting);
    for now in 1..=40 {
        owner.publish(two, now);
        owner.signal(two);
        assert!(owner.service(now));
    }
    assert_eq!(owner.presents(one), 0);
    assert_eq!(owner.presents(two), 41);
    owner.signal(one);
    assert!(owner.dispatch.capacity(one));
    assert!(owner.service(41));
    assert_eq!(owner.presents(one), 1);
    owner.publish(one, 42);
    owner.dispatch.find_mut(one).unwrap().gpu_pending = true;
    assert!(owner.dispatch.retire(one, false));
    assert!(!owner.dispatch.capacity(one));
    assert!(!owner.remove(one));
    owner.publish(two, 42);
    owner.signal(two);
    assert!(owner.service(42));
    let mut old = one;
    old.presenter += 1;
    assert!(!owner.dispatch.completed(old));
    assert!(owner.dispatch.completed(one));
    owner.presenters.retain(|(candidate, _)| *candidate != one);
    assert!(owner.dispatch.erase(one));
    owner.publish(two, 43);
    owner.signal(two);
    assert!(owner.service(43));
    assert_eq!(owner.presents(two), 43);
    let mut replacement = one;
    replacement.output.incarnation += 1;
    replacement.presenter += 1;
    owner.add(replacement);
    owner.publish(replacement, 44);
    assert!(!owner.dispatch.capacity(one));
    owner.signal(replacement);
    assert!(owner.service(44));
}

#[test]
fn simultaneous_capacity_round_robins_and_flush_waits() {
    let one = presenter_identity(1, 1);
    let two = presenter_identity(2, 1);
    let mut owner = FakeOwner::new();
    owner.add(one);
    owner.add(two);
    for now in 0..100 {
        owner.publish(one, now);
        owner.publish(two, now);
        owner.signal(one);
        owner.signal(two);
        assert!(owner.service(now));
        assert!(owner.service(now));
    }
    assert_eq!(owner.presents(one), 100);
    assert_eq!(owner.presents(two), 100);
    for window in owner.order.windows(2) {
        assert_ne!(window[0], window[1]);
    }
    owner.publish(one, 101);
    owner.publish(two, 101);
    owner.dispatch.find_mut(one).unwrap().capacity_waiting = true;
    owner.dispatch.find_mut(two).unwrap().capacity_waiting = true;
    owner.signal(one);
    owner.signal(two);
    assert!(owner.dispatch.capacity(one));
    assert!(owner.dispatch.capacity(two));
    assert!(owner.service(101));
    assert!(owner.service(101));
    owner.dispatch.find_mut(one).unwrap().gpu_pending = true;
    assert!(owner.dispatch.retire(one, true));
    assert!(!owner.dispatch.flushed(two));
    assert!(!owner.dispatch.capacity(one));
    let mut wrong = one;
    wrong.output.incarnation += 1;
    assert!(!owner.dispatch.flushed(wrong));
    assert!(!owner.dispatch.completed(wrong));
    assert!(owner.dispatch.flushed(one));
    assert!(!owner.dispatch.erase(one));
    owner.publish(two, 102);
    owner.signal(two);
    assert!(owner.service(102));
    assert!(owner.dispatch.completed(one));
    owner.presenters.retain(|(candidate, _)| *candidate != one);
    assert!(owner.dispatch.erase(one));
    let duplicate = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        owner.add(one);
    }));
    assert!(duplicate.is_err());
}

#[test]
fn dispatcher_rejects_stale_grants_and_handles_busy() {
    let one = presenter_identity(1, 1);
    let mut dispatch = PresenterDispatcher::new();
    {
        let state = dispatch.add(one);
        state.pending = true;
        state.eligible = true;
        state.due = Some(10);
    }
    for mutate in [
        |key: &mut PresenterIdentity| key.presenter += 1,
        |key: &mut PresenterIdentity| key.adapter.generation += 1,
        |key: &mut PresenterIdentity| key.adapter.id += 1,
        |key: &mut PresenterIdentity| key.producer.generation += 1,
        |key: &mut PresenterIdentity| key.producer.id += 1,
    ] {
        let mut bad = one;
        mutate(&mut bad);
        assert!(!dispatch.capacity(bad));
    }
    assert!(dispatch.capacity(one));
    assert!(dispatch.next(9).is_none());
    dispatch.find_mut(one).unwrap().eligible = false;
    assert!(dispatch.next(10).is_none());
    dispatch.find_mut(one).unwrap().eligible = true;
    assert!(dispatch.next(10).is_some());
    let mut generation = Generations::new();
    generation.host = 1;
    let record = OutputRecord::new(
        OutputIdentity {
            id: 9,
            incarnation: 3,
        },
        generation,
        PAUSED,
        Certificate::default(),
    );
    let token = litewall_core::coverage::Token {
        output: 3,
        shell: 1,
        host: 1,
        session: 1,
        event: 1,
        output_id: 0,
        topology: 0,
    };
    assert!(record.accepts(token));
    let mut wrong = token;
    wrong.output += 1;
    assert!(!record.accepts(wrong));
    wrong = token;
    wrong.host += 1;
    assert!(!record.accepts(wrong));

    let mut owner = FakeOwner::new();
    owner.add(one);
    let two = presenter_identity(2, 1);
    owner.add(two);
    owner.publish(one, 0);
    owner.dispatch.find_mut(one).unwrap().capacity_ready = true;
    owner.dispatch.find_mut(one).unwrap().gpu_pending = true;
    assert_eq!(owner.dispatch.busy(one), Busy::Waiting);
    owner.publish(two, 0);
    owner.signal(two);
    assert!(owner.service(0));
    assert!(!owner.dispatch.find(one).unwrap().capacity_ready);
    assert!(owner.dispatch.find(one).unwrap().gpu_pending);
    assert!(owner.dispatch.capacity(one));
    assert_eq!(owner.dispatch.busy(one), Busy::Unsupported);
    assert!(owner.dispatch.find(one).unwrap().retiring);
    assert!(!owner.dispatch.find(two).unwrap().retiring);
    assert!(owner.dispatch.find(one).unwrap().gpu_pending);
    owner.publish(two, 1);
    owner.signal(two);
    assert!(owner.service(1));
    assert_eq!(owner.dispatch.busy(one), Busy::Rejected);
}

type Payload = Arc<u32>;
type Fanout = ProducerFanout<Payload>;

fn compatibility() -> ProducerCompatibility {
    ProducerCompatibility {
        adapter: ResourceIdentity {
            id: 1,
            generation: 1,
        },
        device: 123,
        asset: AssetRevision {
            path: "fixture".into(),
            volume: 1,
            file: 2,
            size: 3,
            modified: 4,
        },
        format: DecodeProfile {
            width: 1920,
            height: 1080,
            rate: 30,
            denominator: 1,
            codec: 264,
            profile: 100,
            subtype: 12,
            aperture: litewall_core::coverage::Rect::new(0, 0, 1920, 1080),
            color: 709,
            stream: 0,
        },
        timeline: 1,
        epoch: 1,
        suspension: 1,
        rate_milli: 1000,
    }
}

struct ProducerOwner {
    producer: Fanout,
    dispatch: PresenterDispatcher,
    order: Vec<PresenterIdentity>,
    renders: u64,
}

impl ProducerOwner {
    fn new() -> Self {
        Self {
            producer: ProducerFanout::new(
                compatibility(),
                ResourceIdentity {
                    id: 1,
                    generation: 1,
                },
            ),
            dispatch: PresenterDispatcher::new(),
            order: Vec::new(),
            renders: 0,
        }
    }

    fn add(&mut self, key: PresenterIdentity) {
        assert!(self.producer.attach(key, &compatibility()));
        let state = self.dispatch.add(key);
        state.eligible = true;
        assert!(self.producer.state(key, true, false));
    }

    fn decode(
        &mut self,
        pts: i64,
        duration: i64,
        due: i64,
    ) -> std::sync::Arc<litewall_core::producer::Frame<Payload>> {
        let request = self.producer.request().expect("one useful producer read");
        assert!(self.producer.callback(request));
        let frame = self
            .producer
            .publish(
                request,
                Arc::new(self.producer.reads() as u32),
                pts,
                duration,
                due,
            )
            .expect("bounded shared decoded frame");
        let identities: Vec<PresenterIdentity> = self
            .dispatch
            .records()
            .iter()
            .map(|record| record.identity)
            .collect();
        for identity in identities {
            if let Some(pending) = self.producer.pending(identity) {
                let state = self.dispatch.find_mut(identity).unwrap();
                state.pending = true;
                state.capacity_ready = true;
                state.due = Some(pending.due());
            }
        }
        frame
    }

    fn present(&mut self, now: i64) -> bool {
        let Some(state) = self.dispatch.next(now) else {
            return false;
        };
        let identity = state.identity;
        let frame = self.producer.pending(identity).expect("only due frame");
        assert!(frame.due() <= now);
        assert!(self.producer.submit(identity, frame.clone()));
        assert!(self.producer.presented(identity, frame.sequence));
        state.gpu_pending = true;
        state.pending = false;
        state.capacity_ready = false;
        state.due = None;
        self.order.push(identity);
        self.renders += 1;
        true
    }

    fn complete(&mut self, key: PresenterIdentity, sequence: u64) {
        assert!(self.producer.complete(key, sequence));
        assert!(self.dispatch.completed(key));
    }
}

#[test]
fn producer_shares_one_decode_between_two_presenters() {
    let a = presenter_identity(1, 1);
    let b = presenter_identity(2, 2);
    let mut owner = ProducerOwner::new();
    owner.add(a);
    owner.add(b);
    for n in 0..100i64 {
        let frame = owner.decode(n * 333_333, 333_333, n * 333_333);
        let pending_a = owner.producer.pending(a);
        let pending_b = owner.producer.pending(b);
        assert!(pending_a.is_some() && pending_b.is_some());
        let (pending_a, pending_b) = (pending_a.unwrap(), pending_b.unwrap());
        assert!(Arc::ptr_eq(&pending_a, &pending_b));
        assert!(Arc::ptr_eq(&pending_a.payload, &pending_b.payload));
        assert!(owner.present(n * 333_333));
        assert!(owner.present(n * 333_333));
        owner.complete(a, frame.sequence);
        owner.complete(b, frame.sequence);
    }
    assert_eq!(owner.producer.reads(), 100);
    assert_eq!(owner.producer.decoded(), 100);
    assert_eq!(owner.renders, 200);
    assert!(owner.producer.high_water() <= 3);
}

#[test]
fn covered_and_capacity_blocked_consumers_do_not_demand() {
    let a = presenter_identity(1, 1);
    let b = presenter_identity(2, 2);
    let mut owner = ProducerOwner::new();
    owner.add(a);
    owner.add(b);
    assert!(owner.producer.state(a, false, false));
    owner.dispatch.find_mut(a).unwrap().eligible = false;
    let first = owner.decode(0, 333_333, 0);
    assert!(owner.producer.pending(a).is_none());
    assert!(owner.present(0));
    assert_eq!(owner.order.last().copied(), Some(b));
    owner.complete(b, first.sequence);
    drop(first);
    assert!(owner.producer.state(b, false, false));
    owner.dispatch.find_mut(b).unwrap().eligible = false;
    assert!(!owner.producer.useful());
    assert!(owner.producer.request().is_none());
    let reads = owner.producer.reads();
    for _ in 0..30 {
        assert!(owner.producer.request().is_none());
    }
    assert_eq!(owner.producer.reads(), reads);

    let mut owner = ProducerOwner::new();
    owner.add(a);
    owner.add(b);
    assert!(owner.producer.state(a, true, true));
    owner.dispatch.find_mut(a).unwrap().capacity_waiting = true;
    for n in 0..40i64 {
        let frame = owner.decode(n, 1, n);
        assert!(owner.producer.pending(a).is_none());
        assert!(owner.present(n));
        assert_eq!(owner.order.last().copied(), Some(b));
        owner.complete(b, frame.sequence);
    }
    assert!(owner.producer.state(b, true, true));
    assert!(owner.producer.request().is_none());
    assert!(owner.producer.surfaces() <= 2);
    owner.dispatch.find_mut(a).unwrap().eligible = true;
    assert!(owner.dispatch.available(a));
    assert!(owner.producer.state(a, true, false));
    assert!(!owner.producer.offer(a, 100, 1));
    let frame = owner.decode(100, 1, 100);
    assert!(owner.present(100));
    assert_eq!(owner.order.last().copied(), Some(a));
    owner.complete(a, frame.sequence);
}

#[test]
fn producer_retirement_holds_shared_payload_until_final_completion() {
    let a = presenter_identity(1, 1);
    let b = presenter_identity(2, 2);
    let mut owner = ProducerOwner::new();
    owner.add(a);
    owner.add(b);
    let frame = owner.decode(0, 1, 0);
    let payload = Arc::downgrade(&frame.payload);
    let sequence = frame.sequence;
    assert!(owner.present(0));
    assert!(owner.present(0));
    drop(frame);
    assert!(owner.producer.detach(a));
    assert!(owner.dispatch.retire(a, false));
    assert!(!owner.producer.erase(a));
    let mut wrong = a;
    wrong.output.incarnation += 1;
    assert!(!owner.producer.complete(wrong, sequence));
    wrong = a;
    wrong.presenter += 1;
    assert!(!owner.producer.complete(wrong, sequence));
    owner.complete(b, sequence);
    assert!(payload.upgrade().is_some());
    let next = owner.decode(1, 1, 1);
    assert!(owner.present(1));
    assert!(payload.upgrade().is_some());
    owner.complete(a, sequence);
    assert!(payload.upgrade().is_none());
    assert!(owner.producer.erase(a));
    assert!(owner.dispatch.erase(a));
    assert!(!owner.producer.attach(a, &compatibility()));
    assert!(owner.producer.pending(a).is_none());
    assert!(!owner.producer.submit(a, next.clone()));
    owner.complete(b, next.sequence);
}

#[test]
fn producer_epoch_advance_and_callback_nonces() {
    let a = presenter_identity(1, 1);
    let b = presenter_identity(2, 2);
    let mut owner = ProducerOwner::new();
    owner.add(a);
    owner.add(b);
    let first = owner.decode(0, 1, 0);
    let sequence = first.sequence;
    assert!(owner.present(0));
    assert!(owner.present(0));
    drop(first);
    assert!(owner.producer.advance(
        ResourceIdentity {
            id: 1,
            generation: 2
        },
        2
    ));
    let stale = ProducerToken {
        adapter: ResourceIdentity {
            id: 1,
            generation: 1,
        },
        producer: ResourceIdentity {
            id: 1,
            generation: 1,
        },
        epoch: 1,
        read: 1,
    };
    assert!(owner
        .producer
        .publish(stale, Arc::new(1), 0, 1, 1)
        .is_none());
    owner.complete(a, sequence);
    owner.complete(b, sequence);
    let mut a2 = a;
    a2.producer.generation = 2;
    let mut b2 = b;
    b2.producer.generation = 2;
    if let Some(state) = owner.dispatch.find_mut(a) {
        state.identity.producer = ResourceIdentity {
            id: 1,
            generation: 2,
        };
    }
    if let Some(state) = owner.dispatch.find_mut(b) {
        state.identity.producer = ResourceIdentity {
            id: 1,
            generation: 2,
        };
    }
    let loop_frame = owner.decode(0, 1, 1);
    assert!(owner.present(1));
    assert!(owner.present(1));
    owner.complete(a2, loop_frame.sequence);
    owner.complete(b2, loop_frame.sequence);
    drop(loop_frame);
    let request = owner.producer.request().expect("next callback reserved");
    let mut stale_read = request;
    stale_read.read -= 1;
    assert!(!owner.producer.callback(stale_read));
    assert!(owner.producer.callback(request));
    let last = owner
        .producer
        .publish(request, Arc::new(3), 1, 1, 2)
        .expect("current producer frame");
    assert!(owner
        .producer
        .publish(request, Arc::new(3), 1, 1, 2)
        .is_none());
    assert!(Arc::strong_count(&last) > 0);
}

#[test]
fn producer_compatibility_and_pool_budget() {
    let compatibility = compatibility();
    let mut fanout = Fanout::new(
        compatibility.clone(),
        ResourceIdentity {
            id: 1,
            generation: 1,
        },
    );
    let key = PresenterIdentity {
        adapter: ResourceIdentity {
            id: 1,
            generation: 1,
        },
        producer: ResourceIdentity {
            id: 1,
            generation: 1,
        },
        ..presenter_identity(9, 1)
    };
    let mut incompatible = Vec::new();
    let mut add = |mutate: fn(&mut ProducerCompatibility)| {
        let mut changed = compatibility.clone();
        mutate(&mut changed);
        incompatible.push(changed);
    };
    add(|value| value.adapter.id += 1);
    add(|value| value.adapter.generation += 1);
    add(|value| value.device += 1);
    add(|value| value.asset.file += 1);
    add(|value| value.asset.modified += 1);
    add(|value| value.asset.size += 1);
    add(|value| value.asset.path = "other".into());
    add(|value| value.format.profile += 1);
    add(|value| value.format.subtype += 1);
    add(|value| value.format.rate += 1);
    add(|value| value.format.aperture.left += 1);
    add(|value| value.format.color += 1);
    add(|value| value.epoch += 1);
    add(|value| value.timeline += 1);
    add(|value| value.suspension += 1);
    add(|value| value.rate_milli = 500);
    for changed in incompatible {
        assert!(!fanout.attach(key, &changed));
    }
    assert!(fanout.attach(key, &compatibility));
    let mut cross = key;
    cross.output.id += 1;
    cross.adapter.id += 1;
    assert!(!fanout.attach(cross, &compatibility));

    let a = presenter_identity(1, 1);
    let b = presenter_identity(2, 2);
    let mut owner = ProducerOwner::new();
    owner.add(a);
    owner.add(b);
    let first = owner.decode(0, 1, 0);
    let sequence = first.sequence;
    assert!(owner.present(0));
    assert!(owner.present(0));
    owner.complete(b, sequence);
    drop(first);
    assert!(owner.producer.state(a, true, true));
    owner.dispatch.find_mut(a).unwrap().capacity_waiting = true;
    let second = owner.decode(1, 1, 1);
    assert!(owner.present(1));
    drop(second);
    let obsolete = owner.decode(2, 1, 2);
    drop(obsolete);
    assert_eq!(owner.producer.surfaces(), 3);
    assert!(owner.producer.drop(b));
    owner.producer.expire_latest(100, 1);
    assert_eq!(owner.producer.surfaces(), 2);
    assert!(owner.producer.request().is_some());
    assert!(!owner.producer.complete(a, sequence + 1));
}

#[test]
fn admission_close_rejects_publication_atomically() {
    use litewall_core::admission::Admission;
    use litewall_core::coverage::Token;
    use litewall_core::policy::{FULLSCREEN, INVALID_HOST};
    let admission = Admission::new(PAUSED | FULLSCREEN, Certificate::default());
    let token = Token {
        output: 1,
        shell: 1,
        host: 1,
        session: 1,
        event: 1,
        output_id: 1,
        topology: 1,
    };
    let mut proof = Certificate {
        token,
        serial: 1,
        positive: true,
        witnesses: 1,
        observed_at: 1000,
        expires_at: 1000 + litewall_core::coverage::CERTIFICATE_AGE_US,
    };
    assert!(admission.issue(&proof, Some(1000)));
    admission.close();
    assert!(!admission.issue(&proof, Some(2000)));
    assert!(!admission.renew(&proof, 2000, token, Some(2000), None));
    assert_eq!(
        admission.read(false, Some(2000)).gates & (PAUSED | FULLSCREEN | INVALID_HOST),
        PAUSED | FULLSCREEN | INVALID_HOST
    );
    assert_eq!(admission.mask(0, Some(2000)).effective(2000), INVALID_HOST);
    let _ = &mut proof;
}

#[test]
fn timeline_join_keeps_playing_producer_clock() {
    let mut timeline = litewall_core::policy::Timeline::new();
    timeline.observe(666_666, 333_333).unwrap();
    let first = timeline.deadline(666_666, 10_000_000).unwrap();
    timeline.observe(999_999, 333_333).unwrap();
    let second = timeline.deadline(999_999, 10_000_100).unwrap();
    assert_eq!(second - first, 333_333);
    assert_eq!(timeline.deadline(999_999, 20_000_000).unwrap(), second);
    timeline.resume();
    let resumed = timeline.deadline(999_999, 20_000_000).unwrap();
    assert_eq!(resumed, 20_000_000);
    assert_eq!(timeline.source_origin_pts, 666_666);
    timeline.loop_().unwrap();
    timeline.observe(666_666, 333_333).unwrap();
    assert_eq!(
        timeline.deadline(666_666, 20_000_100).unwrap(),
        resumed + 333_333
    );
}

#[test]
fn producer_supports_eight_outputs_and_gpu_key_completion() {
    let mut owner = ProducerOwner::new();
    let mut keys = Vec::new();
    for index in 1..=8u64 {
        let key = presenter_identity(index, index);
        owner.add(key);
        keys.push(key);
    }
    let f1 = owner.decode(0, 16_667, 100);
    for _ in 0..8 {
        assert!(owner.present(100));
    }
    for &key in &keys {
        owner.complete(key, f1.sequence);
    }
    let f2 = owner.decode(16_667, 16_667, 116_667);
    assert!(owner.present(116_667));
    owner.complete(keys[0], f2.sequence);
}
