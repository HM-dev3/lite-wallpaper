use litewall_core::coverage::Rect;
use litewall_core::coverage::{Certificate, CERTIFICATE_AGE_US};
use litewall_core::output_topology::{
    targeted_poster, OutputMapping, OutputOperations, OutputTopology, OutputView, PosterApi,
};
use litewall_core::policy::{DESKTOP_COVERED, FULLSCREEN, INVALID_HOST, PAUSED};
use litewall_core::presenters::{PresenterDispatcher, PresenterIdentity};
use litewall_core::traits::ResourceIdentity;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

struct FakePoster {
    attached: Vec<OutputMapping>,
    images: BTreeMap<String, String>,
    writes: Vec<String>,
    failure: Option<String>,
}

impl FakePoster {
    fn new() -> Self {
        Self {
            attached: Vec::new(),
            images: BTreeMap::new(),
            writes: Vec::new(),
            failure: None,
        }
    }
}

impl PosterApi for FakePoster {
    fn targets(&mut self) -> litewall_core::Result<Vec<OutputMapping>> {
        Ok(self.attached.clone())
    }

    fn set(&mut self, monitor: &str, image: &str) -> litewall_core::Result<bool> {
        self.writes.push(monitor.to_string());
        if self.failure.as_deref() == Some(monitor) {
            return Ok(false);
        }
        self.images.insert(monitor.to_string(), image.to_string());
        Ok(true)
    }

    fn get(&mut self, monitor: &str) -> litewall_core::Result<String> {
        Ok(self.images.get(monitor).cloned().unwrap_or_default())
    }
}

struct Ops<'a> {
    topology: OutputTopology,
    poster: &'a mut FakePoster,
    built: &'a mut u32,
    retired: &'a mut u32,
    next_handle: &'a mut u64,
    host_failure: Option<String>,
    owner: &'a mut PresenterDispatcher,
    presenters: &'a mut BTreeMap<u64, PresenterIdentity>,
    reentrant: bool,
}

impl OutputOperations for Ops<'_> {
    fn retire(&mut self, output: &OutputView) {
        let record = output.media.admission.read(false, Some(1000));
        assert!(!record.lease.positive, "trust before retirement");
        assert!(record.gates & INVALID_HOST != 0, "gate before retirement");
        if let Some(key) = self.presenters.remove(&output.identity.id) {
            assert!(self.owner.retire(key, false));
            assert!(self.owner.erase(key));
        }
        *self.retired += 1;
    }

    fn build(&mut self, output: &OutputView) -> u64 {
        if self.host_failure.as_deref() == Some(output.mapping.monitor.as_str()) {
            return 0;
        }
        let key = PresenterIdentity {
            output: output.identity,
            presenter: output.media.generations.host,
            adapter: ResourceIdentity {
                id: output.mapping.adapter,
                generation: 1,
            },
            producer: ResourceIdentity {
                id: 1,
                generation: 1,
            },
        };
        {
            let state = self.owner.add(key);
            state.eligible = true;
        }
        self.presenters.insert(output.identity.id, key);
        *self.built += 1;
        *self.next_handle += 1;
        if self.reentrant {
            self.topology.begin(&[], true, Some(1000));
        }
        *self.next_handle
    }

    fn poster(&mut self, mapping: &OutputMapping) -> bool {
        targeted_poster(self.poster, mapping, "poster.bmp").unwrap_or(false)
    }
}

struct Fixture {
    topology: OutputTopology,
    owner: PresenterDispatcher,
    poster: FakePoster,
    built: u32,
    retired: u32,
    next_handle: u64,
    host_failure: Option<String>,
    presenters: BTreeMap<u64, PresenterIdentity>,
    reentrant: bool,
}

impl Fixture {
    fn new() -> Self {
        Self {
            topology: OutputTopology::new(),
            owner: PresenterDispatcher::new(),
            poster: FakePoster::new(),
            built: 0,
            retired: 0,
            next_handle: 0,
            host_failure: None,
            presenters: BTreeMap::new(),
            reentrant: false,
        }
    }

    fn ops(&mut self) -> Ops<'_> {
        Ops {
            topology: self.topology.clone(),
            poster: &mut self.poster,
            built: &mut self.built,
            retired: &mut self.retired,
            next_handle: &mut self.next_handle,
            host_failure: self.host_failure.clone(),
            owner: &mut self.owner,
            presenters: &mut self.presenters,
            reentrant: self.reentrant,
        }
    }

    fn commit_with(&mut self, maps: &[OutputMapping], affected: &[u64], unknown: bool) -> bool {
        self.poster.attached = maps.to_vec();
        let ticket = self.topology.begin(affected, unknown, Some(1000));
        let topology = self.topology.clone();
        let mut ops = self.ops();
        topology.commit(ticket, maps, &mut ops, Some(1000))
    }

    fn commit(&mut self, maps: &[OutputMapping]) -> bool {
        self.commit_with(maps, &[], false)
    }

    fn present(
        &mut self,
        output: &Rc<RefCell<litewall_core::output_topology::MappedOutput>>,
        now: i64,
    ) -> u32 {
        let id = output.borrow().media.identity.id;
        let key = match self.presenters.get(&id) {
            Some(key) => *key,
            None => return 0,
        };
        let effective = output
            .borrow()
            .media
            .admission
            .read(true, Some(now))
            .effective(now);
        let state = self.owner.find_mut(key).unwrap();
        state.eligible = effective == 0;
        state.pending = true;
        state.capacity_ready = true;
        state.due = Some(now);
        let Some(selected) = self.owner.next(now) else {
            return 0;
        };
        selected.pending = false;
        u32::from(selected.identity.output.id == id)
    }
}

fn mapping(id: &str, left: i32) -> OutputMapping {
    OutputMapping {
        monitor: id.into(),
        adapter: 1,
        source: (left + 1920) as u32,
        target: (left + 1920) as u32,
        bounds: Rect::new(left, 0, left + 1920, 1080),
        anchor: 123,
        shell_birth: 456,
        refresh_numerator: 60,
        refresh_denominator: 1,
        supported: true,
        dpi: 96,
        ..Default::default()
    }
}

fn certificate(
    output: &Rc<RefCell<litewall_core::output_topology::MappedOutput>>,
    serial: u64,
    at: i64,
) -> Certificate {
    let proof = output.borrow().proof;
    Certificate {
        token: proof,
        serial,
        positive: true,
        observed_at: at,
        expires_at: at + CERTIFICATE_AGE_US,
        witnesses: 1,
    }
}

#[test]
fn topology_publication_renewal_and_masks() {
    let a = mapping("A", -1920);
    let b = mapping("B", 0);
    let c = mapping("C", 1920);
    let mut fixture = Fixture::new();
    assert!(fixture.commit(&[a.clone(), b.clone()]));
    let outputs = fixture.topology.outputs();
    let oa = outputs[0].clone();
    let ob = outputs[1].clone();
    let ka = oa.borrow().callback();
    let kb = ob.borrow().callback();
    let mut ca = certificate(&oa, 1, 1000);
    let cb = certificate(&ob, 1, 1000);
    let proof_a = litewall_core::coverage::classify(&[a.bounds], a.bounds, false, true);
    let proof_b = litewall_core::coverage::classify(&[a.bounds], b.bounds, false, true);
    assert_eq!(proof_a.state, litewall_core::coverage::State::Covered);
    assert_eq!(proof_b.state, litewall_core::coverage::State::Visible);
    assert!(fixture.topology.issue(ka, &ca, Some(1000)));
    assert!(!fixture.topology.issue(kb, &ca, Some(1000)));
    assert!(!ob.borrow().media.admission.issue(&ca, Some(1000)));
    assert_eq!(fixture.present(&oa, 1000), 0);
    assert_eq!(fixture.present(&ob, 1000), 1);
    assert!(fixture.topology.issue(kb, &cb, Some(1000)));
    let ack = oa.borrow().media.admission.read(false, Some(1000));
    oa.borrow().media.admission.acknowledge(ack.clone());
    for index in 1..=20 {
        let at = 1000 + index * 10_000;
        assert!(fixture.topology.renew(ka, &ca, at, Some(at)));
        ca.observed_at = at;
        ca.expires_at = at + CERTIFICATE_AGE_US;
        assert_eq!(fixture.present(&oa, at), 0);
        assert!(oa.borrow().media.admission.read(false, Some(at)).gates & DESKTOP_COVERED != 0);
    }
    assert!(!oa.borrow().media.admission.current_ack(Some(201_000)));
    fixture
        .topology
        .global(PAUSED | FULLSCREEN, Some(201_000))
        .unwrap();
    assert_eq!(
        oa.borrow().media.admission.read(false, Some(201_000)).gates
            & (PAUSED | FULLSCREEN | DESKTOP_COVERED),
        PAUSED | FULLSCREEN | DESKTOP_COVERED
    );
    assert_eq!(
        ob.borrow().media.admission.read(false, Some(201_000)).gates
            & (PAUSED | FULLSCREEN | DESKTOP_COVERED),
        PAUSED | FULLSCREEN | DESKTOP_COVERED
    );
    fixture.topology.global(0, Some(201_000)).unwrap();
    assert!(fixture.topology.local(kb, FULLSCREEN, Some(201_000)));
    assert_eq!(
        oa.borrow().media.admission.read(false, Some(201_000)).gates & FULLSCREEN,
        0
    );
    fixture.topology.local(kb, 0, Some(201_000));
    fixture.topology.local(ka, PAUSED, Some(201_000));
    fixture.topology.global(FULLSCREEN, Some(201_000)).unwrap();
    assert_eq!(
        oa.borrow().media.admission.read(false, Some(201_000)).gates & (PAUSED | FULLSCREEN),
        PAUSED | FULLSCREEN
    );
    assert_eq!(
        ob.borrow().media.admission.read(false, Some(201_000)).gates & (PAUSED | FULLSCREEN),
        FULLSCREEN
    );
    fixture.topology.policy(0, ka, 0, Some(201_000)).unwrap();

    let b_handle = ob.borrow().host_handle;
    let b_record = ob.borrow().media.clone();
    let b_revision = ob
        .borrow()
        .media
        .admission
        .read(false, Some(201_000))
        .revision;
    assert!(fixture.commit(&[a.clone(), b.clone(), c.clone()]));
    assert_eq!(
        fixture.topology.find(kb.output.id).unwrap().as_ptr(),
        ob.as_ptr()
    );
    assert_eq!(ob.borrow().host_handle, b_handle);
    assert!(std::sync::Arc::ptr_eq(&ob.borrow().media, &b_record));
    assert!(
        ob.borrow()
            .media
            .admission
            .read(false, Some(201_000))
            .lease
            .positive
    );
    assert_eq!(
        ob.borrow()
            .media
            .admission
            .read(false, Some(201_000))
            .revision,
        b_revision
    );
    let oc = fixture.topology.outputs()[2].clone();
    let kc = oc.borrow().callback();
    let remove = oc.borrow().media.identity.id;
    assert!(fixture.commit_with(&[a.clone(), b.clone()], &[remove], false));
    assert!(!fixture.topology.accepts(kc));
    assert!(fixture.topology.accepts(kb));
    assert_eq!(ob.borrow().host_handle, b_handle);

    let changed = oa.borrow().media.identity.id;
    let old_media = oa.borrow().media.clone();
    let mut changed_mapping = a.clone();
    changed_mapping.anchor = 789;
    let ticket = fixture.topology.begin(&[changed], false, Some(201_000));
    assert!(
        !old_media
            .admission
            .read(false, Some(201_000))
            .lease
            .positive
    );
    assert!(!fixture.topology.renew(ka, &ca, 210_000, Some(210_000)));
    assert!(!old_media
        .admission
        .renew(&ca, 210_000, ca.token, Some(210_000), None));
    fixture.poster.attached = vec![changed_mapping.clone(), b.clone()];
    let topology = fixture.topology.clone();
    let mut ops = fixture.ops();
    assert!(topology.commit(
        ticket,
        &[changed_mapping.clone(), b.clone()],
        &mut ops,
        Some(210_000)
    ));
    let replacement = fixture.topology.find(changed).unwrap();
    assert!(replacement.borrow().callback() != ka);
    assert!(!fixture.topology.issue(ka, &ca, Some(210_000)));
    assert!(!replacement
        .borrow()
        .media
        .admission
        .issue(&ca, Some(210_000)));
    replacement
        .borrow()
        .media
        .admission
        .acknowledge(ack.clone());
    assert!(!replacement
        .borrow()
        .media
        .admission
        .current_ack(Some(210_000)));
    assert_eq!(ob.borrow().host_handle, b_handle);
    assert!(
        ob.borrow()
            .media
            .admission
            .read(false, Some(210_000))
            .lease
            .positive
    );

    let old_ticket = fixture.topology.begin(&[], false, Some(210_000));
    let new_ticket = fixture.topology.begin(&[], false, Some(210_000));
    fixture.poster.attached = vec![changed_mapping.clone(), b.clone()];
    let topology = fixture.topology.clone();
    let mut ops = fixture.ops();
    assert!(!topology.commit(
        old_ticket,
        std::slice::from_ref(&b),
        &mut ops,
        Some(210_000)
    ));
    let topology = fixture.topology.clone();
    let mut ops = fixture.ops();
    assert!(topology.commit(
        new_ticket,
        &[changed_mapping.clone(), b.clone()],
        &mut ops,
        Some(210_000)
    ));
    let replacement_callback = replacement.borrow().callback();
    let topology = fixture.topology.clone();
    let mut ops = fixture.ops();
    assert!(topology.fallback(replacement_callback, &mut ops, Some(210_000)));
    assert!(!replacement.borrow().dynamic);
    assert!(replacement.borrow().poster_verified);
    assert!(ob.borrow().dynamic);
    assert_eq!(ob.borrow().host_handle, b_handle);
    assert_eq!(fixture.poster.writes.last().map(String::as_str), Some("A"));
    assert!(!fixture.topology.accepts(replacement_callback));
    assert_eq!(fixture.present(&ob, cb.expires_at), 1);
    assert!(!fixture
        .topology
        .renew(kb, &cb, cb.expires_at + 1, Some(cb.expires_at + 1)));
    let fresh = certificate(&ob, 2, 300_000);
    assert!(fixture.topology.issue(kb, &fresh, Some(300_000)));
    assert!(fixture.topology.invalidate(kb, Some(300_100)));
    assert!(!fixture.topology.issue(kb, &fresh, Some(300_100)));
    assert!(!ob.borrow().media.admission.issue(&fresh, Some(300_100)));
    let preserved = ob.borrow().host_handle;
    let affected = kb.output.id;
    let unchanged = fixture.topology.begin(&[affected], false, Some(300_100));
    assert!(!fixture.topology.accepts(kb));
    fixture.poster.attached = vec![changed_mapping.clone(), b.clone()];
    let topology = fixture.topology.clone();
    let mut ops = fixture.ops();
    assert!(topology.commit(
        unchanged,
        &[changed_mapping, b.clone()],
        &mut ops,
        Some(300_100)
    ));
    assert_eq!(ob.borrow().host_handle, preserved);
    assert!(!fixture.topology.issue(kb, &fresh, Some(300_100)));
}

#[test]
fn topology_failures_are_scoped_and_reentrancy_aborts() {
    let a = mapping("A", -1920);
    let b = mapping("B", 0);
    let mut failure = Fixture::new();
    failure.poster.failure = Some("A".into());
    assert!(failure.commit(&[a.clone(), b.clone()]));
    assert!(!failure.topology.outputs()[0].borrow().dynamic);
    assert!(!failure.topology.outputs()[0].borrow().poster_verified);
    assert!(failure.topology.outputs()[1].borrow().dynamic);
    let mut host_failure = Fixture::new();
    host_failure.host_failure = Some("A".into());
    assert!(host_failure.commit(&[a.clone(), b.clone()]));
    assert!(!host_failure.topology.outputs()[0].borrow().dynamic);
    assert!(host_failure.topology.outputs()[1].borrow().dynamic);
    let mut unsupported = Fixture::new();
    let mut unsupported_a = a.clone();
    unsupported_a.supported = false;
    assert!(unsupported.commit(&[unsupported_a, b.clone()]));
    assert!(!unsupported.topology.outputs()[0].borrow().dynamic);
    assert!(unsupported.topology.outputs()[1].borrow().dynamic);

    let mut api = FakePoster::new();
    api.attached = vec![b.clone()];
    assert!(!targeted_poster(&mut api, &a, "poster.bmp").unwrap_or(false));
    assert!(api.writes.is_empty());
    api.attached = vec![a.clone(), a.clone()];
    assert!(!targeted_poster(&mut api, &a, "poster.bmp").unwrap_or(false));
    assert!(api.writes.is_empty());
    let mut portrait_target = a.clone();
    portrait_target.bounds = litewall_core::coverage::Rect::new(0, 0, 1080, 1920);
    api.attached = vec![a.clone(), b.clone()];
    assert!(targeted_poster(&mut api, &portrait_target, "poster.bmp").unwrap_or(false));

    let mut fixture = Fixture::new();
    assert!(fixture.commit(&[a.clone(), b.clone()]));
    let duplicate = fixture.topology.begin(&[], false, Some(300_100));
    let topology = fixture.topology.clone();
    let mut ops = fixture.ops();
    assert!(!topology.commit(duplicate, &[b.clone(), b.clone()], &mut ops, Some(300_100)));

    let mut reentrant = Fixture::new();
    reentrant.poster.attached = vec![b.clone()];
    reentrant.reentrant = true;
    let ticket = reentrant.topology.begin(&[], false, Some(1000));
    let topology = reentrant.topology.clone();
    let mut ops = reentrant.ops();
    assert!(!topology.commit(ticket, std::slice::from_ref(&b), &mut ops, Some(1000)));
    assert!(reentrant.owner.records().is_empty());
    assert!(reentrant.topology.outputs().is_empty());

    let mut scoped = Fixture::new();
    assert!(scoped.commit(&[a.clone(), b.clone()]));
    let neighbor = scoped.topology.outputs()[1].clone();
    let changed = scoped.topology.outputs()[0].clone();
    let neighbor_key = neighbor.borrow().callback();
    let changed_key = changed.borrow().callback();
    let mut changed_mapping = a.clone();
    changed_mapping.dpi = 144;
    changed_mapping.bounds.left -= 20;
    let changed_id = changed_key.output.id;
    assert!(scoped.commit_with(&[changed_mapping.clone(), b.clone()], &[changed_id], false));
    assert!(!scoped.topology.accepts(changed_key));
    assert!(scoped.topology.accepts(neighbor_key));

    let mut clone_fixture = Fixture::new();
    let clone_a = mapping("clone-A", 0);
    let clone_b = mapping("clone-B", 0);
    let c = mapping("C", 1920);
    assert!(clone_fixture.commit(&[clone_a, clone_b, c.clone()]));
    assert!(!clone_fixture.topology.outputs()[0].borrow().dynamic);
    assert!(!clone_fixture.topology.outputs()[1].borrow().dynamic);
    assert!(clone_fixture.topology.outputs()[2].borrow().dynamic);

    let mut invalid = Fixture::new();
    let mut bad = mapping("bad", 0);
    bad.adapter = 0;
    assert!(invalid.commit(&[bad, c.clone()]));
    assert!(!invalid.topology.outputs()[0].borrow().dynamic);
    assert!(invalid.topology.outputs()[1].borrow().dynamic);

    let mut lost = Fixture::new();
    let la = mapping("lost-A", -1920);
    let lb = mapping("lost-B", 0);
    assert!(lost.commit(&[la.clone(), lb.clone()]));
    let lost_a = lost.topology.outputs()[0].clone();
    let lost_b = lost.topology.outputs()[1].clone();
    let lost_key = lost_a.borrow().callback();
    let survivor = lost_b.borrow().callback();
    assert!(lost.topology.host_lost(lost_key, Some(1000)));
    assert!(lost.commit_with(&[la.clone(), lb.clone()], &[], false));
    assert!(!lost.topology.accepts(lost_key));
    let new_host = lost.topology.find(lost_key.output.id).unwrap();
    assert!(new_host.borrow().media.generations.host != lost_key.host);
    assert!(lost.topology.accepts(survivor));
    assert_eq!(
        lost.topology.find(survivor.output.id).unwrap().as_ptr(),
        lost_b.as_ptr()
    );
    let _ = INVALID_HOST;
    let _ = DESKTOP_COVERED;
}
