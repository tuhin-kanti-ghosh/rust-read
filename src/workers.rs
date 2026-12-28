use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use eframe::egui;

use crate::library::{collect_pdfs, default_scan_roots};
use crate::pdf::{PdfDocument, RenderedPage, render_file_page};

pub const THUMB_WIDTH: u32 = 420;

#[derive(Debug, Clone)]
pub struct PdfInfo {
    pub path: PathBuf,
    pub page_count: usize,
    pub page_sizes: Vec<[f32; 2]>,
}

#[derive(Debug)]
pub struct OpenResult {
    pub path: PathBuf,
    pub result: Result<PdfInfo, String>,
}

#[derive(Debug)]
pub enum WorkerEvent {
    Scanned(Vec<PathBuf>),
    Opened(OpenResult),
    PageRendered {
        path: PathBuf,
        page: usize,
        target_width: u32,
        result: Result<RenderedPage, String>,
    },
    PageDropped {
        path: PathBuf,
        page: usize,
        target_width: u32,
    },
    ThumbRendered {
        path: PathBuf,
        pages: Option<usize>,
        result: Result<RenderedPage, String>,
    },
    ThumbDropped {
        path: PathBuf,
    },
}

#[derive(Clone)]
struct PageRequest {
    path: PathBuf,
    page: usize,
    target_width: u32,
}

struct PdfRequests {
    open: Sender<PathBuf>,
    page: Sender<PageRequest>,
    thumb: Sender<PathBuf>,
}

pub struct Workers {
    events_rx: Receiver<WorkerEvent>,
    scan_tx: Sender<()>,
    pdf_requests: Option<PdfRequests>,
    pdf_threads: Vec<JoinHandle<()>>,
}

impl Drop for Workers {
    fn drop(&mut self) {
        // Let in-progress Poppler calls finish before the process unloads native libraries.
        drop(self.pdf_requests.take());
        for thread in self.pdf_threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl Workers {
    pub fn new(ctx: egui::Context, initial_scan: bool) -> Self {
        let (events_tx, events_rx) = mpsc::channel();
        let (scan_tx, scan_rx) = mpsc::channel::<()>();
        let (open_tx, open_rx) = mpsc::channel::<PathBuf>();
        let (page_tx, page_rx) = mpsc::channel::<PageRequest>();
        let (thumb_tx, thumb_rx) = mpsc::channel::<PathBuf>();

        {
            let ctx = ctx.clone();
            let events_tx = events_tx.clone();
            thread::Builder::new()
                .name("rust-read-scan".into())
                .spawn(move || scan_worker(ctx, events_tx, scan_rx))
                .expect("spawn scan worker");
        }
        let open_thread = {
            let ctx = ctx.clone();
            let events_tx = events_tx.clone();
            thread::Builder::new()
                .name("rust-read-open".into())
                .spawn(move || open_worker(ctx, events_tx, open_rx))
                .expect("spawn open worker")
        };
        let page_thread = {
            let ctx = ctx.clone();
            let events_tx = events_tx.clone();
            thread::Builder::new()
                .name("rust-read-pages".into())
                .spawn(move || page_worker(ctx, events_tx, page_rx))
                .expect("spawn page worker")
        };
        let thumb_thread = {
            let ctx = ctx.clone();
            let events_tx = events_tx.clone();
            thread::Builder::new()
                .name("rust-read-thumbs".into())
                .spawn(move || thumb_worker(ctx, events_tx, thumb_rx))
                .expect("spawn thumbnail worker")
        };

        if initial_scan {
            let _ = scan_tx.send(());
        }

        Self {
            events_rx,
            scan_tx,
            pdf_requests: Some(PdfRequests {
                open: open_tx,
                page: page_tx,
                thumb: thumb_tx,
            }),
            pdf_threads: vec![open_thread, page_thread, thumb_thread],
        }
    }

    pub fn rescan(&self) {
        let _ = self.scan_tx.send(());
    }

    pub fn open(&self, path: PathBuf) {
        let _ = self.pdf_requests.as_ref().unwrap().open.send(path);
    }

    pub fn render_page(&self, path: PathBuf, page: usize, target_width: u32) {
        let _ = self.pdf_requests.as_ref().unwrap().page.send(PageRequest {
            path,
            page,
            target_width,
        });
    }

    pub fn render_thumb(&self, path: PathBuf) {
        let _ = self.pdf_requests.as_ref().unwrap().thumb.send(path);
    }

    pub fn try_recv(&self) -> Result<WorkerEvent, TryRecvError> {
        self.events_rx.try_recv()
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Result<WorkerEvent, RecvTimeoutError> {
        self.events_rx.recv_timeout(timeout)
    }
}

fn notify(ctx: &egui::Context, events_tx: &Sender<WorkerEvent>, event: WorkerEvent) {
    let _ = events_tx.send(event);
    ctx.request_repaint();
}

fn scan_worker(ctx: egui::Context, events_tx: Sender<WorkerEvent>, scan_rx: Receiver<()>) {
    while scan_rx.recv().is_ok() {
        while scan_rx.try_recv().is_ok() {}
        let mut pdfs = Vec::new();
        for root in default_scan_roots() {
            pdfs.extend(collect_pdfs(&root));
        }
        pdfs.sort();
        pdfs.dedup();
        notify(&ctx, &events_tx, WorkerEvent::Scanned(pdfs));
    }
}

fn open_worker(ctx: egui::Context, events_tx: Sender<WorkerEvent>, open_rx: Receiver<PathBuf>) {
    while let Ok(mut path) = open_rx.recv() {
        loop {
            match open_rx.try_recv() {
                Ok(newer) => path = newer,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        let result = match PdfDocument::open(&path) {
            Ok(doc) => {
                let page_count = doc.page_count();
                if page_count == 0 {
                    Err("document has no pages".to_string())
                } else {
                    Ok(PdfInfo {
                        path: path.clone(),
                        page_count,
                        page_sizes: doc.page_sizes(),
                    })
                }
            }
            Err(err) => Err(err),
        };
        notify(
            &ctx,
            &events_tx,
            WorkerEvent::Opened(OpenResult { path, result }),
        );
    }
}

fn page_worker(ctx: egui::Context, events_tx: Sender<WorkerEvent>, page_rx: Receiver<PageRequest>) {
    while let Ok(mut job) = page_rx.recv() {
        loop {
            match page_rx.try_recv() {
                Ok(newer) => {
                    notify(
                        &ctx,
                        &events_tx,
                        WorkerEvent::PageDropped {
                            path: job.path,
                            page: job.page,
                            target_width: job.target_width,
                        },
                    );
                    job = newer;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        let result = render_file_page(&job.path, job.page, job.target_width);
        notify(
            &ctx,
            &events_tx,
            WorkerEvent::PageRendered {
                path: job.path,
                page: job.page,
                target_width: job.target_width,
                result,
            },
        );
    }
}

fn thumb_worker(ctx: egui::Context, events_tx: Sender<WorkerEvent>, thumb_rx: Receiver<PathBuf>) {
    while let Ok(mut path) = thumb_rx.recv() {
        loop {
            match thumb_rx.try_recv() {
                Ok(newer) => {
                    notify(&ctx, &events_tx, WorkerEvent::ThumbDropped { path });
                    path = newer;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        let rendered = PdfDocument::open(&path).and_then(|doc| {
            let pages = doc.page_count();
            if pages == 0 {
                return Err("document has no pages".to_string());
            }
            doc.render_thumbnail(THUMB_WIDTH, 2 * THUMB_WIDTH)
                .map(|page| (pages, page))
        });
        let (pages, result) = match rendered {
            Ok((pages, page)) => (Some(pages), Ok(page)),
            Err(err) => (None, Err(err)),
        };
        notify(
            &ctx,
            &events_tx,
            WorkerEvent::ThumbRendered {
                path,
                pages,
                result,
            },
        );
    }
}
