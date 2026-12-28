#[cfg(feature = "desktop")]
use iced::Executor as Interface;
#[cfg(feature = "mobile")]
use iced_futures::Executor as Interface;

/// Iced's stock tokio executor starts one worker thread per CPU core. The UI's
/// async work (timers, a channel relay, short storage tasks) needs far less,
/// and every extra parked worker is another thread the scheduler may wake to
/// steal work on each event.
pub(crate) struct Executor(tokio::runtime::Runtime);

impl Interface for Executor
{
    fn new() -> Result<Self, std::io::Error>
    {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("snack-ui-rt")
            .enable_all()
            .build()
            .map(Self)
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static)
    {
        drop(self.0.spawn(future));
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R
    {
        let _guard = self.0.enter();
        f()
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T
    {
        self.0.block_on(future)
    }
}
