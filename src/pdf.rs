use std::ffi::{CStr, CString, c_char, c_double, c_int, c_uint, c_void};
use std::path::Path;
use std::ptr::{self, NonNull};

const CAIRO_FORMAT_ARGB32: c_int = 0;
const MAX_RENDER_WIDTH: u32 = 2400;
const MIN_RENDER_WIDTH: u32 = 32;

#[repr(C)]
struct PopplerDocument {
    _private: [u8; 0],
}

#[repr(C)]
struct PopplerPage {
    _private: [u8; 0],
}

#[repr(C)]
struct CairoSurface {
    _private: [u8; 0],
}

#[repr(C)]
struct Cairo {
    _private: [u8; 0],
}

#[repr(C)]
struct GError {
    domain: c_uint,
    code: c_int,
    message: *mut c_char,
}

unsafe extern "C" {
    fn g_filename_to_uri(
        filename: *const c_char,
        hostname: *const c_char,
        error: *mut *mut GError,
    ) -> *mut c_char;
    fn g_free(mem: *mut c_void);
    fn g_error_free(error: *mut GError);
    fn g_object_unref(object: *mut c_void);

    fn poppler_document_new_from_file(
        uri: *const c_char,
        password: *const c_char,
        error: *mut *mut GError,
    ) -> *mut PopplerDocument;
    fn poppler_document_get_n_pages(document: *mut PopplerDocument) -> c_int;
    fn poppler_document_get_page(document: *mut PopplerDocument, index: c_int) -> *mut PopplerPage;
    fn poppler_page_get_size(page: *mut PopplerPage, width: *mut c_double, height: *mut c_double);
    fn poppler_page_render(page: *mut PopplerPage, cairo: *mut Cairo);

    fn cairo_image_surface_create(format: c_int, width: c_int, height: c_int) -> *mut CairoSurface;
    fn cairo_image_surface_get_data(surface: *mut CairoSurface) -> *mut u8;
    fn cairo_image_surface_get_stride(surface: *mut CairoSurface) -> c_int;
    fn cairo_surface_flush(surface: *mut CairoSurface);
    fn cairo_surface_destroy(surface: *mut CairoSurface);
    fn cairo_surface_status(surface: *mut CairoSurface) -> c_int;
    fn cairo_status_to_string(status: c_int) -> *const c_char;
    fn cairo_create(target: *mut CairoSurface) -> *mut Cairo;
    fn cairo_destroy(cr: *mut Cairo);
    fn cairo_set_source_rgb(cr: *mut Cairo, red: c_double, green: c_double, blue: c_double);
    fn cairo_paint(cr: *mut Cairo);
    fn cairo_scale(cr: *mut Cairo, sx: c_double, sy: c_double);
}

fn take_glib_error(error: *mut GError) -> String {
    if error.is_null() {
        return "unknown Poppler error".to_string();
    }
    // SAFETY: non-null GError owned by us from a GLib/Poppler call.
    unsafe {
        let message = if (*error).message.is_null() {
            "unknown Poppler error".to_string()
        } else {
            CStr::from_ptr((*error).message)
                .to_string_lossy()
                .into_owned()
        };
        g_error_free(error);
        message
    }
}

struct DocumentGuard(NonNull<PopplerDocument>);

impl Drop for DocumentGuard {
    fn drop(&mut self) {
        // SAFETY: guard owns one GObject reference.
        unsafe { g_object_unref(self.0.as_ptr().cast()) };
    }
}

struct PageGuard(NonNull<PopplerPage>);

impl Drop for PageGuard {
    fn drop(&mut self) {
        // SAFETY: guard owns one GObject reference.
        unsafe { g_object_unref(self.0.as_ptr().cast()) };
    }
}

struct SurfaceGuard(NonNull<CairoSurface>);

impl Drop for SurfaceGuard {
    fn drop(&mut self) {
        // SAFETY: guard owns the cairo surface.
        unsafe { cairo_surface_destroy(self.0.as_ptr()) };
    }
}

struct CairoGuard(NonNull<Cairo>);

impl Drop for CairoGuard {
    fn drop(&mut self) {
        // SAFETY: guard owns the cairo context.
        unsafe { cairo_destroy(self.0.as_ptr()) };
    }
}

#[derive(Debug, Clone)]
pub struct RenderedPage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub struct PdfDocument {
    doc: DocumentGuard,
    page_count: usize,
}

impl PdfDocument {
    pub fn open(path: &Path) -> Result<Self, String> {
        let c_path = CString::new(path.as_os_str().as_encoded_bytes())
            .map_err(|_| "path contains an interior NUL byte".to_string())?;

        // SAFETY: all pointers are valid for the duration of each call; GLib owns returned strings.
        unsafe {
            let mut uri_error: *mut GError = ptr::null_mut();
            let uri = g_filename_to_uri(c_path.as_ptr(), ptr::null(), &mut uri_error);
            if uri.is_null() {
                return Err(format!(
                    "cannot open '{}': {}",
                    path.display(),
                    take_glib_error(uri_error)
                ));
            }

            let mut open_error: *mut GError = ptr::null_mut();
            let raw_doc = poppler_document_new_from_file(uri, ptr::null(), &mut open_error);
            g_free(uri.cast());
            let Some(doc) = NonNull::new(raw_doc) else {
                return Err(format!(
                    "cannot open '{}': {}",
                    path.display(),
                    take_glib_error(open_error)
                ));
            };

            let page_count = poppler_document_get_n_pages(doc.as_ptr()).max(0) as usize;
            Ok(Self {
                doc: DocumentGuard(doc),
                page_count,
            })
        }
    }

    pub fn page_count(&self) -> usize {
        self.page_count
    }

    fn page_guard(&self, page: usize) -> Result<PageGuard, String> {
        if page >= self.page_count {
            return Err(format!(
                "page {} is out of range (document has {} pages)",
                page + 1,
                self.page_count
            ));
        }
        // SAFETY: document alive; Poppler returns a new page reference or NULL.
        let raw = unsafe { poppler_document_get_page(self.doc.0.as_ptr(), page as c_int) };
        NonNull::new(raw)
            .map(PageGuard)
            .ok_or_else(|| format!("could not load page {}", page + 1))
    }

    pub fn page_size(&self, page: usize) -> Result<[f32; 2], String> {
        let page = self.page_guard(page)?;
        let mut width = 0.0;
        let mut height = 0.0;
        // SAFETY: page handle alive; out-pointers are valid.
        unsafe { poppler_page_get_size(page.0.as_ptr(), &mut width, &mut height) };
        let width = width as f32;
        let height = height as f32;
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err("page has invalid dimensions".to_string());
        }
        Ok([width, height])
    }

    pub fn page_sizes(&self) -> Vec<[f32; 2]> {
        (0..self.page_count)
            .map(|index| self.page_size(index).unwrap_or([612.0, 792.0]))
            .collect()
    }

    pub fn render_page(
        &self,
        page_index: usize,
        target_width_px: u32,
    ) -> Result<RenderedPage, String> {
        let page = self.page_guard(page_index)?;
        let width_pt = {
            let mut w = 0.0;
            let mut h = 0.0;
            // SAFETY: page handle alive; out-pointers are valid.
            unsafe { poppler_page_get_size(page.0.as_ptr(), &mut w, &mut h) };
            if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
                return Err("page has invalid dimensions".to_string());
            }
            [w, h]
        };

        let target_width = target_width_px.clamp(MIN_RENDER_WIDTH, MAX_RENDER_WIDTH);
        let scale = target_width as f64 / width_pt[0];
        let pixel_width = target_width as c_int;
        let pixel_height =
            ((width_pt[1] * scale).round() as i64).clamp(1, MAX_RENDER_WIDTH as i64 * 4) as c_int;

        // SAFETY: all cairo/poppler objects are checked and owned by guards.
        unsafe {
            let raw_surface =
                cairo_image_surface_create(CAIRO_FORMAT_ARGB32, pixel_width, pixel_height);
            let surface = NonNull::new(raw_surface)
                .ok_or_else(|| "could not allocate render surface".to_string())?;
            let surface = SurfaceGuard(surface);
            let status = cairo_surface_status(surface.0.as_ptr());
            if status != 0 {
                let msg = CStr::from_ptr(cairo_status_to_string(status))
                    .to_string_lossy()
                    .into_owned();
                return Err(format!("could not allocate page bitmap: {msg}"));
            }

            let raw_cr = cairo_create(surface.0.as_ptr());
            let cr = CairoGuard(
                NonNull::new(raw_cr)
                    .ok_or_else(|| "could not create render context".to_string())?,
            );

            // Paint an opaque white sheet so transparent PDFs stay readable.
            cairo_set_source_rgb(cr.0.as_ptr(), 1.0, 1.0, 1.0);
            cairo_paint(cr.0.as_ptr());
            cairo_scale(cr.0.as_ptr(), scale, scale);
            poppler_page_render(page.0.as_ptr(), cr.0.as_ptr());
            drop(cr);

            cairo_surface_flush(surface.0.as_ptr());
            let data = cairo_image_surface_get_data(surface.0.as_ptr());
            if data.is_null() {
                return Err("render surface has no pixel data".to_string());
            }
            let stride = cairo_image_surface_get_stride(surface.0.as_ptr()) as usize;
            let width = pixel_width as usize;
            let height = pixel_height as usize;
            let mut rgba = vec![0u8; width * height * 4];
            for y in 0..height {
                let row = data.add(y * stride) as *const u32;
                let out_row = &mut rgba[y * width * 4..(y + 1) * width * 4];
                for x in 0..width {
                    // Cairo ARGB32 stores 0xAARRGGBB in native-endian u32.
                    let px = *row.add(x);
                    let out = &mut out_row[x * 4..x * 4 + 4];
                    out[0] = ((px >> 16) & 0xff) as u8;
                    out[1] = ((px >> 8) & 0xff) as u8;
                    out[2] = (px & 0xff) as u8;
                    out[3] = 255;
                }
            }
            drop(surface);

            Ok(RenderedPage {
                width: pixel_width as u32,
                height: pixel_height as u32,
                rgba,
            })
        }
    }
}

pub fn render_file_page(
    path: &Path,
    page: usize,
    target_width_px: u32,
) -> Result<RenderedPage, String> {
    PdfDocument::open(path)?.render_page(page, target_width_px)
}
