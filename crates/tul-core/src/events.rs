use crate::types::NodeId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutEvent {
    // Manager-level events
    StateChanged,
    SaveRequested,
    StackChanged {
        stack_id: NodeId,
    },
    ComponentCreated {
        component_id: NodeId,
    },
    PopoutCreated {
        popout_id: String,
        stack_id: NodeId,
    },
    PopoutReady {
        popout_id: String,
    },
    PopoutClosed {
        popout_id: String,
        stack_id: NodeId,
    },
    PopoutRestored {
        stack_id: NodeId,
    },
    Toast {
        message: String,
        kind: ToastKind,
    },

    // Component lifecycle events (matching TulWEB EventEmitter hooks)
    Init {
        component_id: NodeId,
    },
    Active {
        component_id: NodeId,
    },
    Inactive {
        component_id: NodeId,
    },
    Focus {
        component_id: NodeId,
    },
    Defocus {
        component_id: NodeId,
    },
    WillMove {
        component_id: NodeId,
        source_stack: NodeId,
        target_stack: Option<NodeId>,
    },
    DidMove {
        component_id: NodeId,
        source_stack: NodeId,
        target_stack: NodeId,
    },
    Move {
        component_id: NodeId,
    },
    Resize {
        component_id: NodeId,
    },
    BeforeClose {
        component_id: NodeId,
    },
    Destroy {
        component_id: NodeId,
    },
}

