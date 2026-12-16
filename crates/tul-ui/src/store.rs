use gpui_kit::Context;
use tul_store::Store;

/// GPUI-reactive wrapper around [`tul_store::Store`].
pub struct StoreEntity<S, A> {
    store: Store<S, A>,
}

impl<S, A> StoreEntity<S, A>
where
    S: Clone + PartialEq + 'static,
    A: Clone + 'static,
{
    pub fn new(store: Store<S, A>) -> Self {
        Self { store }
    }

    pub fn state(&self) -> &S {
        self.store.state()
    }

    pub fn seq(&self) -> u64 {
        self.store.seq()
    }

    pub fn can_undo(&self) -> bool {
        self.store.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.store.can_redo()
    }

    pub fn dispatch<V: 'static>(&mut self, action: A, cx: &mut Context<V>) {
        let before = self.store.state().clone();
        self.store.dispatch(action);
        if &before != self.store.state() {
            cx.notify();
        }
    }

    pub fn undo<V: 'static>(&mut self, cx: &mut Context<V>) -> bool {
        let changed = self.store.undo();
        if changed {
            cx.notify();
        }
        changed
    }

    pub fn redo<V: 'static>(&mut self, cx: &mut Context<V>) -> bool {
        let changed = self.store.redo();
        if changed {
            cx.notify();
        }
        changed
    }

    pub fn jump_to<V: 'static>(&mut self, seq: u64, cx: &mut Context<V>) -> bool {
        let changed = self.store.jump_to(seq);
        if changed {
            cx.notify();
        }
        changed
    }

    pub fn inner(&self) -> &Store<S, A> {
        &self.store
    }

    pub fn inner_mut(&mut self) -> &mut Store<S, A> {
        &mut self.store
    }
}
