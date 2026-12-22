use block2::RcBlock;
use dispatch2::{
    _dispatch_source_type_memorypressure, DispatchObject, DispatchQueue, DispatchRetained,
    DispatchSource, dispatch_source_memorypressure_flags_t, dispatch_source_type_t,
};

pub struct Pressure(DispatchRetained<DispatchSource>);

impl Pressure {
    pub fn watch(changed: impl Fn() + Send + Sync + 'static) -> Self {
        let queue = DispatchQueue::new("roundup.memory-pressure", None);
        let mask = dispatch_source_memorypressure_flags_t::DISPATCH_MEMORYPRESSURE_NORMAL.0
            | dispatch_source_memorypressure_flags_t::DISPATCH_MEMORYPRESSURE_WARN.0
            | dispatch_source_memorypressure_flags_t::DISPATCH_MEMORYPRESSURE_CRITICAL.0;
        // SAFETY: the type is libdispatch's own static memory-pressure source type, whose handle is
        // 0 and whose mask holds only memory-pressure flags.
        let source = unsafe {
            DispatchSource::new(
                (&raw const _dispatch_source_type_memorypressure).cast_mut()
                    as dispatch_source_type_t,
                0,
                mask as usize,
                Some(&queue),
            )
        };
        let handler = RcBlock::new(changed);
        // SAFETY: the source copies the block, and the closure is Send + Sync, so it may run on the
        // source's queue.
        unsafe { source.set_event_handler_with_block(RcBlock::as_ptr(&handler)) };
        source.resume();
        Self(source)
    }
}

impl Drop for Pressure {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
