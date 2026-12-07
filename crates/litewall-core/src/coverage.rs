//! Opaque-geometry coverage classification, bounded witness proofs and the
//! one-deadline coalescer used by the runtime.

pub const RECTANGLE_LIMIT: usize = 256;
pub const WINDOW_LIMIT: usize = 4096;
pub const CERTIFICATE_AGE_US: i64 = 2_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

pub fn clip(a: Rect, b: Rect) -> Rect {
    Rect {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    }
}

pub fn area(rect: Rect) -> u64 {
    if rect.right <= rect.left || rect.bottom <= rect.top {
        return 0;
    }
    let width = i64::from(rect.right) - i64::from(rect.left);
    let height = i64::from(rect.bottom) - i64::from(rect.top);
    (width as u64) * (height as u64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    Visible,
    Partial,
    Covered,
    #[default]
    Unknown,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Visible => "VISIBLE",
            State::Partial => "PARTIAL",
            State::Covered => "COVERED",
            State::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CoverageResult {
    pub state: State,
    pub covered_area: u64,
    pub target_area: u64,
    pub rectangles: usize,
}

pub fn classify(input: &[Rect], target: Rect, uncertain: bool, complete: bool) -> CoverageResult {
    let mut result = CoverageResult {
        target_area: area(target),
        ..Default::default()
    };
    if !complete || result.target_area == 0 || input.len() > RECTANGLE_LIMIT {
        return result;
    }
    let mut rectangles: Vec<Rect> = Vec::with_capacity(input.len());
    let mut edges: Vec<i32> = Vec::with_capacity(input.len() * 2);
    for rect in input {
        let rect = clip(*rect, target);
        if area(rect) == 0 {
            continue;
        }
        rectangles.push(rect);
        edges.push(rect.left);
        edges.push(rect.right);
    }
    result.rectangles = rectangles.len();
    edges.sort_unstable();
    edges.dedup();
    let mut intervals: Vec<(i32, i32)> = Vec::new();
    for index in 1..edges.len() {
        let left = edges[index - 1];
        let right = edges[index];
        intervals.clear();
        for rect in &rectangles {
            if rect.left <= left && rect.right >= right {
                intervals.push((rect.top, rect.bottom));
            }
        }
        intervals.sort_unstable();
        let mut height: u64 = 0;
        let mut end = target.top;
        for (top, bottom) in &intervals {
            let top = (*top).max(end);
            if *bottom > top {
                height += u64::from((i64::from(*bottom) - i64::from(top)) as u32);
            }
            end = end.max(*bottom);
        }
        result.covered_area += height * u64::from((i64::from(right) - i64::from(left)) as u32);
    }
    result.state = if result.covered_area == result.target_area {
        State::Covered
    } else if result.covered_area != 0 {
        State::Partial
    } else if uncertain {
        State::Unknown
    } else {
        State::Visible
    };
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Candidate {
    pub own: bool,
    pub shell: bool,
    pub root: bool,
    pub visible: bool,
    pub iconic: bool,
    pub cloaked: bool,
    pub off_output: bool,
    pub metadata_valid: bool,
    pub uncertain_opacity: bool,
    pub uncertain_shape: bool,
}

impl Candidate {
    pub fn ordinary() -> Self {
        Self {
            root: true,
            visible: true,
            metadata_valid: true,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Ignore,
    Accept,
    Uncertain,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventAction {
    Revoke,
    Discover,
    Ignore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventFacts {
    pub witness: bool,
    pub anchor: bool,
    pub accepted: bool,
    pub ordering: bool,
    pub identity_known: bool,
    pub visible: bool,
    pub helper_lifetime: bool,
}

/// Membership precedes both visibility and the coarse object/root filter.
pub fn event_action(facts: EventFacts) -> EventAction {
    if facts.witness || facts.anchor {
        return EventAction::Revoke;
    }
    if !facts.accepted {
        return EventAction::Ignore;
    }
    if facts.ordering || !facts.identity_known {
        return EventAction::Revoke;
    }
    if facts.helper_lifetime && !facts.visible {
        return EventAction::Ignore;
    }
    EventAction::Discover
}

pub fn filter(candidate: &Candidate) -> Filter {
    if candidate.own
        || candidate.shell
        || !candidate.root
        || !candidate.visible
        || candidate.iconic
        || candidate.cloaked
        || candidate.off_output
    {
        return Filter::Ignore;
    }
    if !candidate.metadata_valid || candidate.uncertain_opacity || candidate.uncertain_shape {
        return Filter::Uncertain;
    }
    Filter::Accept
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Token {
    pub output: u64,
    pub shell: u64,
    pub host: u64,
    pub session: u64,
    pub event: u64,
    pub output_id: u64,
    pub topology: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Certificate {
    pub token: Token,
    pub serial: u64,
    pub observed_at: i64,
    pub expires_at: i64,
    pub witnesses: usize,
    pub positive: bool,
}

impl Default for Certificate {
    fn default() -> Self {
        Self {
            token: Token::default(),
            serial: 0,
            observed_at: 0,
            expires_at: i64::MAX,
            witnesses: 0,
            positive: false,
        }
    }
}

impl Certificate {
    pub fn revoke(&mut self) {
        self.serial += 1;
        self.positive = false;
        self.witnesses = 0;
        self.expires_at = i64::MAX;
    }

    pub fn due(&self, now: i64) -> bool {
        self.positive && now >= self.expires_at
    }

    pub fn issue(
        &mut self,
        captured: Token,
        current: Token,
        observed: i64,
        now: i64,
        count: usize,
        proved: bool,
    ) -> bool {
        if !proved
            || captured != current
            || count == 0
            || count > RECTANGLE_LIMIT
            || observed < 0
            || now < observed
            || observed > i64::MAX - CERTIFICATE_AGE_US
            || now - observed >= CERTIFICATE_AGE_US
        {
            return false;
        }
        self.revoke();
        self.token = current;
        self.observed_at = observed;
        self.expires_at = observed + CERTIFICATE_AGE_US;
        self.witnesses = count;
        self.positive = true;
        true
    }
}

/// Selects a deterministic bounded witness set whose union covers the target.
pub fn sufficient(input: &[Rect], target: Rect) -> Vec<usize> {
    if input.len() > RECTANGLE_LIMIT || area(target) == 0 {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..input.len()).collect();
    order.sort_by(|&a, &b| {
        let left = area(clip(input[a], target));
        let right = area(clip(input[b], target));
        if left == right {
            a.cmp(&b)
        } else {
            right.cmp(&left)
        }
    });
    let mut selected: Vec<usize> = Vec::with_capacity(input.len());
    let mut proof: Vec<Rect> = Vec::with_capacity(input.len());
    let mut covered: u64 = 0;
    for &index in &order {
        proof.push(input[index]);
        let next = classify(&proof, target, false, true).covered_area;
        if next > covered {
            selected.push(index);
            covered = next;
        } else {
            proof.pop();
        }
        if covered == area(target) {
            break;
        }
    }
    if covered != area(target) {
        return Vec::new();
    }
    let mut index = selected.len();
    while index > 0 {
        proof.clear();
        for (position, chosen) in selected.iter().enumerate() {
            if position != index - 1 {
                proof.push(input[*chosen]);
            }
        }
        if classify(&proof, target, false, true).state == State::Covered {
            selected.remove(index - 1);
        }
        index -= 1;
    }
    proof.clear();
    for chosen in &selected {
        proof.push(input[*chosen]);
    }
    if classify(&proof, target, false, true).state == State::Covered {
        selected
    } else {
        Vec::new()
    }
}

/// One deadline, no job queue and no periodic backstop. Time uses monotonic us.
#[derive(Debug, Clone)]
pub struct Coalescer {
    pub event_generation: u64,
    pub lease_generation: u64,
    pub discovery_generation: u64,
    pub dirty: bool,
    pub deadline: i64,
    pub first_event: i64,
    pub state: State,
}

impl Default for Coalescer {
    fn default() -> Self {
        Self {
            event_generation: 0,
            lease_generation: 0,
            discovery_generation: 0,
            dirty: false,
            deadline: i64::MAX,
            first_event: 0,
            state: State::Unknown,
        }
    }
}

impl Coalescer {
    pub fn discover(&mut self, now: i64) {
        self.discovery_generation = self.discovery_generation.wrapping_add(1);
        if !self.dirty {
            self.dirty = true;
            self.first_event = now;
            self.deadline = now + 50_000;
        }
    }

    pub fn invalidate(&mut self, now: i64, immediate: bool) {
        self.event_generation = self.event_generation.wrapping_add(1);
        self.state = State::Unknown;
        self.discover(now);
        if immediate {
            self.deadline = now;
        }
    }

    pub fn lease_changed(&mut self, now: i64) {
        self.lease_generation = self.lease_generation.wrapping_add(1);
        self.invalidate(now, true);
    }

    pub fn cancel(&mut self) {
        self.lease_generation = self.lease_generation.wrapping_add(1);
        self.event_generation = self.event_generation.wrapping_add(1);
        self.discovery_generation = self.discovery_generation.wrapping_add(1);
        self.dirty = false;
        self.deadline = i64::MAX;
        self.state = State::Unknown;
    }

    pub fn due(&self, now: i64) -> bool {
        self.dirty && now >= self.deadline
    }

    pub fn publish(&mut self, events: u64, lease: u64, result: State, discovery: u64) -> bool {
        if events != self.event_generation
            || lease != self.lease_generation
            || (discovery != u64::MAX && discovery != self.discovery_generation)
        {
            return false;
        }
        self.state = result;
        self.dirty = false;
        self.deadline = i64::MAX;
        true
    }
}
