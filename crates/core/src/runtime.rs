use async_channel::Receiver;
use std::future::Future;
use tokio::runtime::{Builder, Runtime};

/// Results cross the executor boundary; GPUI entities stay on the UI thread.
pub struct Background {
    runtime: Option<Runtime>,
}

impl Background {
    pub fn new() -> std::io::Result<Self> {
        Ok(Self {
            runtime: Some(
                Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()?,
            ),
        })
    }
    pub fn dispatch<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Receiver<T> {
        let (send, receive) = async_channel::bounded(1);
        self.runtime
            .as_ref()
            .expect("runtime exists until Drop")
            .spawn(async move {
                let _ = send.send(work.await).await;
            });
        receive
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}
