use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use gtk4::glib;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

type OnceCallback = Box<dyn FnOnce()>;
type ProgressCallback = Box<dyn FnMut()>;

thread_local! {
    static ONCE_CBS: RefCell<HashMap<u64, OnceCallback>> = RefCell::new(HashMap::new());
    static PROGRESS_CBS: RefCell<HashMap<u64, ProgressCallback>> = RefCell::new(HashMap::new());
}

/// Runs `work` on a background OS thread and invokes `on_done` on the GLib main thread
/// immediately upon completion (zero polling timers, zero extra crates).
///
/// `on_done` does not need to be `Send`, so it may safely capture `Rc<...>` UI handles.
pub fn spawn_once<T, Work, OnDone>(work: Work, on_done: OnDone)
where
    T: Send + 'static,
    Work: FnOnce() -> T + Send + 'static,
    OnDone: FnOnce(T) + 'static,
{
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let slot: std::sync::Arc<std::sync::Mutex<Option<T>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));
    let slot_cb = std::sync::Arc::clone(&slot);

    ONCE_CBS.with(|map| {
        map.borrow_mut().insert(
            id,
            Box::new(move || {
                let value = slot_cb.lock().ok().and_then(|mut g| g.take());
                if let Some(v) = value {
                    on_done(v);
                }
            }),
        );
    });

    std::thread::spawn(move || {
        let result = work();
        if let Ok(mut g) = slot.lock() {
            *g = Some(result);
        }
        glib::MainContext::default().invoke(move || {
            let cb = ONCE_CBS.with(|map| map.borrow_mut().remove(&id));
            if let Some(f) = cb {
                f();
            }
        });
    });
}

/// Thread-safe handle passed to `spawn_stream` workers to emit progress updates
/// directly onto the GLib main thread without polling.
pub struct StreamSender<P: Send + 'static> {
    id: u64,
    queue: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<P>>>,
}

impl<P: Send + 'static> StreamSender<P> {
    pub fn send(&self, item: P) {
        if let Ok(mut q) = self.queue.lock() {
            q.push_back(item);
        }
        let id = self.id;
        glib::MainContext::default().invoke(move || {
            PROGRESS_CBS.with(|map| {
                if let Some(cb) = map.borrow_mut().get_mut(&id) {
                    cb();
                }
            });
        });
    }
}

/// Runs `work` on a background OS thread, forwarding streamed progress items `P` to
/// `on_progress` and the final result `R` to `on_done` on the GLib main thread.
///
/// Both `on_progress` and `on_done` may capture `!Send` `Rc<...>` UI handles.
pub fn spawn_stream<P, R, Work, OnProgress, OnDone>(
    work: Work,
    mut on_progress: OnProgress,
    on_done: OnDone,
) where
    P: Send + 'static,
    R: Send + 'static,
    Work: FnOnce(StreamSender<P>) -> R + Send + 'static,
    OnProgress: FnMut(P) + 'static,
    OnDone: FnOnce(R) + 'static,
{
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let queue: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<P>>> =
        std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
    let result_slot: std::sync::Arc<std::sync::Mutex<Option<R>>> =
        std::sync::Arc::new(std::sync::Mutex::new(None));

    let queue_cb = std::sync::Arc::clone(&queue);
    PROGRESS_CBS.with(|map| {
        map.borrow_mut().insert(
            id,
            Box::new(move || {
                loop {
                    let next = queue_cb.lock().ok().and_then(|mut q| q.pop_front());
                    match next {
                        Some(item) => on_progress(item),
                        None => break,
                    }
                }
            }),
        );
    });

    let result_cb = std::sync::Arc::clone(&result_slot);
    ONCE_CBS.with(|map| {
        map.borrow_mut().insert(
            id,
            Box::new(move || {
                // Flush any trailing progress updates before finalizing.
                let flush = PROGRESS_CBS.with(|map| map.borrow_mut().remove(&id));
                if let Some(mut f) = flush {
                    f();
                }
                let value = result_cb.lock().ok().and_then(|mut g| g.take());
                if let Some(v) = value {
                    on_done(v);
                }
            }),
        );
    });

    let sender = StreamSender { id, queue };
    std::thread::spawn(move || {
        let result = work(sender);
        if let Ok(mut g) = result_slot.lock() {
            *g = Some(result);
        }
        glib::MainContext::default().invoke(move || {
            let cb = ONCE_CBS.with(|map| map.borrow_mut().remove(&id));
            if let Some(f) = cb {
                f();
            }
        });
    });
}
