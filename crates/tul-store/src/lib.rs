use std::collections::VecDeque;

use serde::Serialize;

pub trait Reducer<S, A> {
    fn reduce(&self, state: &S, action: &A) -> S;
}

impl<S, A, F> Reducer<S, A> for F
where
    F: Fn(&S, &A) -> S,
{
    fn reduce(&self, state: &S, action: &A) -> S {
        (self)(state, action)
    }
}

pub trait Middleware<S, A> {
    /// Return `false` to cancel/drop the action before reduction.
    fn before_reduce(&mut self, _state: &S, _action: &A) -> bool {
        true
    }

    fn after_reduce(&mut self, _prev: &S, _next: &S, _action: &A) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SubscriptionId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionRecord<S, A> {
    pub seq: u64,
    pub action: A,
    pub state: S,
}

trait Subscriber<S>: Send + Sync {
    fn id(&self) -> SubscriptionId;
    fn notify(&mut self, prev: &S, next: &S);
}

struct SliceSubscriber<S, T, Sel, Cb> {
    id: SubscriptionId,
    selector: Sel,
    on_change: Cb,
    _marker: std::marker::PhantomData<fn(&S) -> T>,
}

impl<S, T, Sel, Cb> Subscriber<S> for SliceSubscriber<S, T, Sel, Cb>
where
    T: PartialEq,
    Sel: Fn(&S) -> T + Send + Sync,
    Cb: FnMut(&T) + Send + Sync,
{
    fn id(&self) -> SubscriptionId {
        self.id
    }

    fn notify(&mut self, prev: &S, next: &S) {
        let old_slice = (self.selector)(prev);
        let new_slice = (self.selector)(next);
        if old_slice != new_slice {
            (self.on_change)(&new_slice);
        }
    }
}

pub struct Store<S, A> {
    state: S,
    seq: u64,
    reducer: Box<dyn Reducer<S, A> + Send + Sync>,
    middlewares: Vec<Box<dyn Middleware<S, A> + Send + Sync>>,
    subscribers: Vec<Box<dyn Subscriber<S>>>,
    next_sub_id: u64,
    pending_actions: VecDeque<A>,
    dispatching: bool,
    max_history: usize,
    history: Vec<ActionRecord<S, A>>,
    redo_stack: Vec<ActionRecord<S, A>>,
    initial_state: S,
}

impl<S, A> Store<S, A>
where
    S: Clone + PartialEq + 'static,
    A: Clone + 'static,
{
    pub fn new<R>(initial: S, reducer: R) -> Self
    where
        R: Reducer<S, A> + Send + Sync + 'static,
    {
        Self {
            initial_state: initial.clone(),
            state: initial,
            seq: 0,
            reducer: Box::new(reducer),
            middlewares: Vec::new(),
            subscribers: Vec::new(),
            next_sub_id: 1,
            pending_actions: VecDeque::new(),
            dispatching: false,
            max_history: 0,
            history: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn with_history(mut self, max_entries: usize) -> Self {
        self.max_history = max_entries;
        self
    }

    pub fn add_middleware<M>(&mut self, mw: M)
    where
        M: Middleware<S, A> + Send + Sync + 'static,
    {
        self.middlewares.push(Box::new(mw));
    }

    pub fn state(&self) -> &S {
        &self.state
    }

    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn history(&self) -> &[ActionRecord<S, A>] {
        &self.history
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn subscribe_slice<T, Sel, Cb>(&mut self, selector: Sel, on_change: Cb) -> SubscriptionId
    where
        T: PartialEq + 'static,
        Sel: Fn(&S) -> T + Send + Sync + 'static,
        Cb: FnMut(&T) + Send + Sync + 'static,
    {
        let id = SubscriptionId(self.next_sub_id);
        self.next_sub_id += 1;
        self.subscribers.push(Box::new(SliceSubscriber {
            id,
            selector,
            on_change,
            _marker: std::marker::PhantomData,
        }));
        id
    }

    pub fn unsubscribe(&mut self, id: SubscriptionId) -> bool {
        let before = self.subscribers.len();
        self.subscribers.retain(|s| s.id() != id);
        self.subscribers.len() != before
    }

    pub fn dispatch(&mut self, action: A) {
        self.pending_actions.push_back(action);
        if self.dispatching {
            return;
        }
        self.dispatching = true;
        while let Some(act) = self.pending_actions.pop_front() {
            self.process_single(act);
        }
        self.dispatching = false;
    }

    fn process_single(&mut self, action: A) {
        for mw in &mut self.middlewares {
            if !mw.before_reduce(&self.state, &action) {
                return;
            }
        }

        let prev = self.state.clone();
        let next = self.reducer.reduce(&prev, &action);
        self.seq += 1;
        self.state = next.clone();

        if self.max_history > 0 {
            self.redo_stack.clear();
            self.history.push(ActionRecord {
                seq: self.seq,
                action: action.clone(),
                state: next.clone(),
            });
            if self.history.len() > self.max_history {
                let overflow = self.history.len() - self.max_history;
                self.history.drain(0..overflow);
            }
        }

        for mw in &mut self.middlewares {
            mw.after_reduce(&prev, &next, &action);
        }

        if prev != next {
            self.notify_subscribers(&prev, &next);
        }
    }

    fn notify_subscribers(&mut self, prev: &S, next: &S) {
        let mut subs = std::mem::take(&mut self.subscribers);
        for sub in &mut subs {
            sub.notify(prev, next);
        }
        // Preserve any subscribers added or removed? Restore remaining ones.
        if self.subscribers.is_empty() {
            self.subscribers = subs;
        } else {
            subs.extend(std::mem::take(&mut self.subscribers));
            self.subscribers = subs;
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(last) = self.history.pop() else {
            return false;
        };
        let prev = self.state.clone();
        self.redo_stack.push(last);
        let restored = self
            .history
            .last()
            .map(|r| r.state.clone())
            .unwrap_or_else(|| self.initial_state.clone());
        self.state = restored.clone();
        if prev != restored {
            self.notify_subscribers(&prev, &restored);
        }
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(record) = self.redo_stack.pop() else {
            return false;
        };
        let prev = self.state.clone();
        let restored = record.state.clone();
        self.history.push(record);
        self.state = restored.clone();
        if prev != restored {
            self.notify_subscribers(&prev, &restored);
        }
        true
    }

    pub fn jump_to(&mut self, seq: u64) -> bool {
        if seq == 0 {
            let prev = self.state.clone();
            let all: Vec<_> = self.history.drain(..).collect();
            for r in all.into_iter().rev() {
                self.redo_stack.push(r);
            }
            self.state = self.initial_state.clone();
            if prev != self.state {
                let next = self.state.clone();
                self.notify_subscribers(&prev, &next);
            }
            return true;
        }
        if let Some(pos) = self.history.iter().position(|r| r.seq == seq) {
            let prev = self.state.clone();
            let tail: Vec<_> = self.history.drain((pos + 1)..).collect();
            for r in tail.into_iter().rev() {
                self.redo_stack.push(r);
            }
            let restored = self.history[pos].state.clone();
            self.state = restored.clone();
            if prev != restored {
                self.notify_subscribers(&prev, &restored);
            }
            return true;
        }
        false
    }
}

impl<S, A> Store<S, A>
where
    S: Serialize,
{
    pub fn snapshot_json(&self) -> serde_json::Value {
        serde_json::to_value(&self.state).unwrap_or(serde_json::Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
    struct AppState {
        count: i32,
        label: String,
    }

    #[derive(Clone, Debug)]
    enum AppAction {
        Inc,
        SetLabel(String),
        Blocked,
    }

    fn app_reducer(state: &AppState, action: &AppAction) -> AppState {
        match action {
            AppAction::Inc => AppState {
                count: state.count + 1,
                label: state.label.clone(),
            },
            AppAction::SetLabel(l) => AppState {
                count: state.count,
                label: l.clone(),
            },
            AppAction::Blocked => state.clone(),
        }
    }

    #[test]
    fn dispatch_reduces_and_notifies_only_changed_slices() {
        let mut store = Store::new(
            AppState {
                count: 0,
                label: "init".into(),
            },
            app_reducer,
        );
        let count_hits = Arc::new(Mutex::new(0usize));
        let label_hits = Arc::new(Mutex::new(0usize));

        let ch = Arc::clone(&count_hits);
        store.subscribe_slice(|s| s.count, move |_| {
            *ch.lock().unwrap() += 1;
        });
        let lh = Arc::clone(&label_hits);
        store.subscribe_slice(|s| s.label.clone(), move |_| {
            *lh.lock().unwrap() += 1;
        });

        store.dispatch(AppAction::Inc);
        assert_eq!(store.state().count, 1);
        assert_eq!(*count_hits.lock().unwrap(), 1);
        assert_eq!(*label_hits.lock().unwrap(), 0);

        store.dispatch(AppAction::SetLabel("next".into()));
        assert_eq!(*count_hits.lock().unwrap(), 1);
        assert_eq!(*label_hits.lock().unwrap(), 1);
    }

    #[test]
    fn middleware_can_intercept_and_log_actions() {
        struct BlockMw(Arc<Mutex<Vec<String>>>);
        impl Middleware<AppState, AppAction> for BlockMw {
            fn before_reduce(&mut self, _state: &AppState, action: &AppAction) -> bool {
                !matches!(action, AppAction::Blocked)
            }
            fn after_reduce(&mut self, _prev: &AppState, next: &AppState, _action: &AppAction) {
                self.0.lock().unwrap().push(format!("count={}", next.count));
            }
        }

        let log = Arc::new(Mutex::new(Vec::new()));
        let mut store = Store::new(
            AppState {
                count: 0,
                label: "init".into(),
            },
            app_reducer,
        );
        store.add_middleware(BlockMw(Arc::clone(&log)));
        store.dispatch(AppAction::Blocked);
        assert_eq!(store.seq(), 0);
        store.dispatch(AppAction::Inc);
        assert_eq!(store.seq(), 1);
        assert_eq!(log.lock().unwrap().as_slice(), &["count=1"]);
    }

    #[test]
    fn undo_redo_and_time_travel_jump_to() {
        let mut store = Store::new(
            AppState {
                count: 0,
                label: "a".into(),
            },
            app_reducer,
        )
        .with_history(10);

        store.dispatch(AppAction::Inc);
        store.dispatch(AppAction::Inc);
        store.dispatch(AppAction::SetLabel("b".into()));
        assert_eq!(store.state().count, 2);
        assert_eq!(store.state().label, "b");

        assert!(store.undo());
        assert_eq!(store.state().label, "a");
        assert_eq!(store.state().count, 2);

        assert!(store.redo());
        assert_eq!(store.state().label, "b");

        assert!(store.jump_to(1));
        assert_eq!(store.state().count, 1);
        assert_eq!(store.state().label, "a");
        assert!(store.can_redo());

        assert!(store.jump_to(0));
        assert_eq!(store.state().count, 0);
    }
}
