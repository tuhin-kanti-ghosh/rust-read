use std::ffi::{CStr, CString, c_char, c_double, c_int, c_uint, c_void};
use std::path::Path;
use std::ptr::{self, NonNull};

const CAIRO_FORMAT_ARGB32: c_int = 0;
const MAX_RENDER_WIDTH: u32 = 2400;
const RASTER_BAND_HEIGHT: usize = 16_384;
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

    fn cairo_image_surface_create_for_data(
        data: *mut u8,
        format: c_int,
        width: c_int,
        height: c_int,
        stride: c_int,
    ) -> *mut CairoSurface;
    fn cairo_surface_flush(surface: *mut CairoSurface);
    fn cairo_surface_destroy(surface: *mut CairoSurface);
    fn cairo_surface_status(surface: *mut CairoSurface) -> c_int;
    fn cairo_status_to_string(status: c_int) -> *const c_char;
    fn cairo_create(target: *mut CairoSurface) -> *mut Cairo;
    fn cairo_destroy(cr: *mut Cairo);
    fn cairo_set_source_rgb(cr: *mut Cairo, red: c_double, green: c_double, blue: c_double);
    fn cairo_paint(cr: *mut Cairo);
    fn cairo_translate(cr: *mut Cairo, tx: c_double, ty: c_double);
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
        self.render_bitmap(page_index, target_width_px, None)
    }

    pub(crate) fn render_thumbnail(
        &self,
        target_width_px: u32,
        max_height: u32,
    ) -> Result<RenderedPage, String> {
        self.render_bitmap(0, target_width_px, Some(max_height))
    }

    fn render_bitmap(
        &self,
        page_index: usize,
        target_width_px: u32,
        max_height: Option<u32>,
    ) -> Result<RenderedPage, String> {
        let page = self.page_guard(page_index)?;
        let [width_pt, height_pt] = {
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
        let mut scale = f64::from(target_width) / width_pt;
        if let Some(max_height) = max_height {
            scale = scale.min(f64::from(max_height) / height_pt);
        }
        let raster_height = (height_pt * scale).round().max(1.0);
        if !scale.is_finite() || raster_height > f64::from(u32::MAX) {
            return Err("page dimensions exceed the rasterizer's range".to_string());
        }
        let pixel_width = (width_pt * scale).round().max(1.0) as u32;
        let pixel_height = raster_height as u32;
        let stride = pixel_width as usize * 4;
        let len = stride
            .checked_mul(pixel_height as usize)
            .ok_or_else(|| "page bitmap exceeds the addressable memory range".to_string())?;
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(len)
            .map_err(|error| format!("could not allocate page bitmap: {error}"))?;
        rgba.resize(len, 0);
        if !rgba.as_ptr().cast::<u32>().is_aligned() {
            return Err("render buffer is not aligned for Cairo".to_string());
        }

        // Keep each Cairo surface within its coordinate range while preserving the full scale.
        let rows_per_band = (pixel_height as usize).min(RASTER_BAND_HEIGHT);
        for (band, pixels) in rgba.chunks_mut(rows_per_band * stride).enumerate() {
            render_band(&page, pixels, stride, scale, band * rows_per_band)?;
        }

        for pixel in rgba.as_chunks_mut::<4>().0 {
            // Cairo ARGB32 stores 0xAARRGGBB in a native-endian word.
            let [_, red, green, blue] = u32::from_ne_bytes(*pixel).to_be_bytes();
            *pixel = [red, green, blue, 255];
        }
        Ok(RenderedPage {
            width: pixel_width,
            height: pixel_height,
            rgba,
        })
    }
}

fn render_band(
    page: &PageGuard,
    pixels: &mut [u8],
    stride: usize,
    scale: f64,
    first_row: usize,
) -> Result<(), String> {
    // SAFETY: the caller provides aligned four-byte pixels, with whole rows.
    // The surface and its context are destroyed before the borrow ends.
    unsafe {
        let raw_surface = cairo_image_surface_create_for_data(
            pixels.as_mut_ptr(),
            CAIRO_FORMAT_ARGB32,
            (stride / 4) as c_int,
            (pixels.len() / stride) as c_int,
            stride as c_int,
        );
        let surface = SurfaceGuard(
            NonNull::new(raw_surface)
                .ok_or_else(|| "could not allocate render surface".to_string())?,
        );
        let status = cairo_surface_status(surface.0.as_ptr());
        if status != 0 {
            let msg = CStr::from_ptr(cairo_status_to_string(status)).to_string_lossy();
            return Err(format!("could not allocate page bitmap: {msg}"));
        }

        let cr = CairoGuard(
            NonNull::new(cairo_create(surface.0.as_ptr()))
                .ok_or_else(|| "could not create render context".to_string())?,
        );

        // Paint an opaque white sheet so transparent PDFs stay readable.
        cairo_set_source_rgb(cr.0.as_ptr(), 1.0, 1.0, 1.0);
        cairo_paint(cr.0.as_ptr());
        cairo_translate(cr.0.as_ptr(), 0.0, -(first_row as f64));
        cairo_scale(cr.0.as_ptr(), scale, scale);
        poppler_page_render(page.0.as_ptr(), cr.0.as_ptr());
        drop(cr);

        cairo_surface_flush(surface.0.as_ptr());
    }
    Ok(())
}

pub fn render_file_page(
    path: &Path,
    page: usize,
    target_width_px: u32,
) -> Result<RenderedPage, String> {
    PdfDocument::open(path)?.render_page(page, target_width_px)
}

unsafe extern "C" {
    fn rr_outline(
        doc: *mut PopplerDocument,
        emit: unsafe extern "C" fn(*mut c_void, *const c_char, c_int, c_int),
        data: *mut c_void,
    );
    fn poppler_page_get_text(page: *mut PopplerPage) -> *mut c_char;
}

#[derive(Debug, Clone)]
pub struct Chapter {
    pub title: String,
    pub page: usize,
    pub depth: usize,
    pub summary: String,
}

impl PdfDocument {
    pub fn outline(&self) -> Vec<Chapter> {
        unsafe extern "C" fn push(
            data: *mut c_void,
            title: *const c_char,
            page: c_int,
            depth: c_int,
        ) {
            // SAFETY: rr_outline calls synchronously with a live title and the supplied vector.
            let (out, title) =
                unsafe { (&mut *data.cast::<Vec<Chapter>>(), CStr::from_ptr(title)) };
            let title = title
                .to_string_lossy()
                .trim()
                .chars()
                .take(240)
                .collect::<String>();
            if !title.is_empty() {
                out.push(Chapter {
                    title,
                    page: page as usize,
                    depth: depth as usize,
                    summary: String::new(),
                });
            }
        }
        let mut entries: Vec<Chapter> = Vec::new();
        // SAFETY: neither argument escapes the synchronous call.
        unsafe {
            rr_outline(
                self.doc.0.as_ptr(),
                push,
                ptr::from_mut(&mut entries).cast(),
            )
        };
        entries.retain(|e| e.page < self.page_count);
        entries
    }
    pub fn text(&self, page: usize) -> Result<String, String> {
        let page = self.page_guard(page)?;
        // SAFETY: page stays alive and the returned UTF-8 allocation is freed exactly once.
        unsafe {
            let raw = poppler_page_get_text(page.0.as_ptr());
            if raw.is_null() {
                return Ok(String::new());
            }
            let text = CStr::from_ptr(raw).to_string_lossy().into_owned();
            g_free(raw.cast());
            Ok(text)
        }
    }
}
