//! Library worker thread: owns the SQLite connection; jobs are closures.
use crossbeam_channel::Sender;
use nexus_library::Library;

type Job = Box<dyn FnOnce(&mut Library) + Send>;

#[derive(Clone)]
pub struct LibHandle {
    tx: Sender<Job>,
}

impl LibHandle {
    pub fn spawn(mut lib: Library) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded::<Job>();
        std::thread::Builder::new()
            .name("nexus-library".into())
            .spawn(move || {
                for job in rx {
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&mut lib))).is_err() {
                        log::error!("library job panicked");
                    }
                }
            })
            .expect("spawn library thread");
        Self { tx }
    }

    /// Fire and forget.
    pub fn call(&self, f: impl FnOnce(&mut Library) + Send + 'static) {
        let _ = self.tx.send(Box::new(f));
    }

    /// Runs and waits for the result (never call from the audio thread).
    pub fn wait<R: Send + 'static>(&self, f: impl FnOnce(&mut Library) -> R + Send + 'static) -> anyhow::Result<R> {
        let (rtx, rrx) = crossbeam_channel::bounded(1);
        self.call(move |l| {
            let _ = rtx.send(f(l));
        });
        rrx.recv().map_err(|_| anyhow::anyhow!("library thread unavailable"))
    }
}
