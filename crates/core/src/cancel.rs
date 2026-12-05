// SPDX-License-Identifier: GPL-3.0-only
// Derived from wormhole-app/wormhole (rust/src/api/wormhole.rs at 9b6c328),
// Copyright (C) 2025 Lukas Heiligenbrunner, GPL-3.0-or-later.
// Changes: no flutter_rust_bridge attributes.

use futures::FutureExt;
use futures::future::{AbortHandle, Abortable, BoxFuture, Either, Shared, pending, select};
use std::future::Future;

/// Cancels a running transfer from another thread, e.g. the UI.
#[derive(Clone)]
pub struct CancelToken {
    handle: AbortHandle,
    cancelled: Shared<BoxFuture<'static, ()>>,
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelToken {
    pub fn new() -> Self {
        let (handle, registration) = AbortHandle::new_pair();
        // The pending future never finishes, so this resolves on abort only.
        let cancelled = Abortable::new(pending::<()>(), registration)
            .map(|_| ())
            .boxed()
            .shared();
        Self { handle, cancelled }
    }

    pub fn cancel(&self) {
        log::info!("Cancelling transfer");
        self.handle.abort();
    }

    pub fn is_cancelled(&self) -> bool {
        self.handle.is_aborted()
    }

    /// Resolves when the transfer gets cancelled, to pass to magic-wormhole.
    pub(crate) fn future(&self) -> Shared<BoxFuture<'static, ()>> {
        self.cancelled.clone()
    }

    /// Runs `future` unless the transfer gets cancelled first; None on cancel.
    pub(crate) async fn guard<T>(&self, future: impl Future<Output = T>) -> Option<T> {
        futures::pin_mut!(future);
        match select(self.future(), future).await {
            Either::Left(_) => None,
            Either::Right((v, _)) => Some(v),
        }
    }
}
