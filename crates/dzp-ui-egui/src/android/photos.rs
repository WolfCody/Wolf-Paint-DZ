//! Paged MediaStore browser. Only IDs and thumbnails cross the worker boundary.
use super::*;
use jni::{
    Env, jni_sig, jni_str,
    objects::{JIntArray, JObject, JObjectArray, JString, JValue},
    vm::JavaVM,
};
use std::sync::mpsc::{self, Receiver};
use winit::platform::android::activity::AndroidApp;
type JResult<T> = jni::errors::Result<T>;
const PAGE: usize = 18;
type Photos = Vec<(i64, Option<egui::ColorImage>)>;

fn resolver<'a>(env: &mut Env<'a>, app: &AndroidApp) -> JResult<JObject<'a>> {
    jni::bind_java_type! {AndroidActivity => "android.app.Activity"}
    let raw: jni::sys::jobject = app.activity_as_ptr() as _;
    let activity = unsafe { env.as_cast_raw::<jni::refs::Global<AndroidActivity>>(&raw)? };
    env.call_method(
        activity.as_ref(),
        jni_str!("getContentResolver"),
        jni_sig!("()Landroid/content/ContentResolver;"),
        &[],
    )?
    .l()
}
fn uri<'a>(env: &mut Env<'a>, id: i64) -> JResult<JObject<'a>> {
    let value = env.new_string(format!("content://media/external/images/media/{id}"))?;
    env.call_static_method(
        jni_str!("android/net/Uri"),
        jni_str!("parse"),
        jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
        &[JValue::Object(&value)],
    )?
    .l()
}

pub(super) fn open(env: &mut Env<'_>, app: &AndroidApp, id: i64) -> JResult<std::fs::File> {
    use std::os::fd::FromRawFd;
    let resolver = resolver(env, app)?;
    let uri = uri(env, id)?;
    let mode = env.new_string("r")?;
    let descriptor = env
        .call_method(
            &resolver,
            jni_str!("openFileDescriptor"),
            jni_sig!("(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"),
            &[JValue::Object(&uri), JValue::Object(&mode)],
        )?
        .l()?;
    if descriptor.is_null() {
        return Err(jni::errors::Error::NullPtr("Photo unavailable"));
    }
    let fd = env
        .call_method(&descriptor, jni_str!("detachFd"), jni_sig!("()I"), &[])?
        .i()?;
    if fd < 0 {
        return Err(jni::errors::Error::NullPtr("Invalid photo descriptor"));
    }
    // detachFd transfers ownership to the caller.
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

fn thumbnail(
    env: &mut Env<'_>,
    resolver: &JObject<'_>,
    id: i64,
) -> JResult<Option<egui::ColorImage>> {
    let uri = uri(env, id)?;
    let size = env.new_object(
        jni_str!("android/util/Size"),
        jni_sig!("(II)V"),
        &[JValue::Int(160), JValue::Int(160)],
    )?;
    let bitmap=env.call_method(resolver,jni_str!("loadThumbnail"),jni_sig!("(Landroid/net/Uri;Landroid/util/Size;Landroid/os/CancellationSignal;)Landroid/graphics/Bitmap;"),&[JValue::Object(&uri),JValue::Object(&size),JValue::Object(&JObject::null())])?.l()?;
    if bitmap.is_null() {
        return Ok(None);
    }
    let w = env
        .call_method(&bitmap, jni_str!("getWidth"), jni_sig!("()I"), &[])?
        .i()?;
    let h = env
        .call_method(&bitmap, jni_str!("getHeight"), jni_sig!("()I"), &[])?
        .i()?;
    if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
        return Ok(None);
    }
    let mut pixels = vec![0; (w * h) as usize];
    let array = JIntArray::new(env, pixels.len())?;
    env.call_method(
        &bitmap,
        jni_str!("getPixels"),
        jni_sig!("([IIIIIII)V"),
        &[
            JValue::Object(&array),
            JValue::Int(0),
            JValue::Int(w),
            JValue::Int(0),
            JValue::Int(0),
            JValue::Int(w),
            JValue::Int(h),
        ],
    )?;
    array.get_region(env, 0, &mut pixels)?;
    env.call_method(&bitmap, jni_str!("recycle"), jni_sig!("()V"), &[])?;
    let mut rgba = vec![0; pixels.len() * 4];
    let _ = crate::android_image_io::argb_row_to_rgba(&pixels, &mut rgba);
    Ok(Some(egui::ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &rgba,
    )))
}

fn page(env: &mut Env<'_>, app: &AndroidApp, offset: i32) -> JResult<(Photos, bool)> {
    let resolver = resolver(env, app)?;
    let collection = env
        .get_static_field(
            jni_str!("android/provider/MediaStore$Images$Media"),
            jni_str!("EXTERNAL_CONTENT_URI"),
            jni_sig!("Landroid/net/Uri;"),
        )?
        .l()?;
    let id = env.new_string("_id")?;
    let columns = JObjectArray::<JString>::new(env, 1, &id)?;
    let order = env.new_string("date_added DESC, _id DESC")?;
    let null = JObject::null();
    let cursor=env.call_method(&resolver,jni_str!("query"),jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),&[JValue::Object(&collection),JValue::Object(columns.as_ref()),JValue::Object(&null),JValue::Object(&null),JValue::Object(&order)])?.l()?;
    if cursor.is_null() {
        return Err(jni::errors::Error::NullPtr("Gallery unavailable"));
    }
    let ids = (|| -> JResult<Vec<i64>> {
        let mut ids = Vec::new();
        for i in 0..=PAGE {
            if !env
                .call_method(
                    &cursor,
                    jni_str!("moveToPosition"),
                    jni_sig!("(I)Z"),
                    &[JValue::Int(offset + i as i32)],
                )?
                .z()?
            {
                break;
            }
            ids.push(
                env.call_method(
                    &cursor,
                    jni_str!("getLong"),
                    jni_sig!("(I)J"),
                    &[JValue::Int(0)],
                )?
                .j()?,
            );
        }
        Ok(ids)
    })();
    env.call_method(&cursor, jni_str!("close"), jni_sig!("()V"), &[])?;
    let ids = ids?;
    let more = ids.len() > PAGE;
    let sdk = env
        .get_static_field(
            jni_str!("android/os/Build$VERSION"),
            jni_str!("SDK_INT"),
            jni_sig!("I"),
        )?
        .i()?;
    let mut photos = Vec::new();
    for id in ids.into_iter().take(PAGE) {
        let preview = if sdk >= 29 {
            match env.with_local_frame(24, |env| thumbnail(env, &resolver, id)) {
                Ok(image) => image,
                Err(_) => {
                    env.exception_clear();
                    None
                }
            }
        } else {
            None
        };
        photos.push((id, preview));
    }
    Ok((photos, more))
}

#[derive(Default)]
pub(super) struct Gallery {
    pending: Option<Receiver<Result<(Photos, bool), String>>>,
    items: Vec<(i64, Option<TextureHandle>)>,
    offset: i32,
    more: bool,
    message: String,
    waiting: bool,
    lost_focus: bool,
}
impl Gallery {
    pub(super) fn start_needed(&self) -> bool {
        self.pending.is_none() && self.items.is_empty() && self.message.is_empty()
    }
    pub(super) fn load(&mut self, app: &AndroidApp, ctx: &egui::Context, offset: i32) {
        let app = app.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.offset = offset;
        self.items.clear();
        self.more = false;
        self.message = "Loading photos…".into();
        std::thread::spawn(move || {
            let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as _) };
            let result = vm
                .attach_current_thread(|env| page(env, &app, offset))
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((items, more))) => {
                self.more = more;
                self.items = items
                    .into_iter()
                    .map(|(id, image)| {
                        (
                            id,
                            image.map(|im| {
                                ctx.load_texture(format!("photo-{id}"), im, TextureOptions::LINEAR)
                            }),
                        )
                    })
                    .collect();
                self.message = if self.items.is_empty() {
                    "No photos available. Choose Allow photos, then Refresh.".into()
                } else {
                    String::new()
                };
            }
            Ok(Err(e)) => self.message = format!("Check photo access and refresh. {e}"),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.message = "Unable to read photos. Try Refresh.".into(),
        }
        self.pending = None;
    }
}
impl DzpApp {
    pub(super) fn photo_grid(&mut self, ctx: &egui::Context) {
        let g = &mut self.photos;
        if g.waiting {
            if !ctx.input(|i| i.focused) {
                g.lost_focus = true;
            } else if g.lost_focus {
                g.waiting = false;
                g.load(&self.android_app, ctx, 0);
            }
        }
        g.poll(ctx);
        let mut pick = None;
        let mut next = None;
        let mut files = false;
        let mut close = false;
        let area = ctx.content_rect();
        egui::Modal::new(egui::Id::unique("photo-grid")).show(ctx, |ui| {
            ui.set_width((area.width() - 40.).clamp(150., 440.));
            ui.heading(if self.as_reference {
                "Choose reference"
            } else {
                "Photo to new layer"
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().interact_size.y = 40.;
                if ui.button("Allow photos").clicked() {
                    g.waiting = true;
                    g.lost_focus = false;
                    storage::request_image_permission(&self.android_app);
                }
                if ui.button("Refresh").clicked() {
                    next = Some(0);
                }
                files = ui.button("Files").clicked();
                close = ui.button("Close").clicked();
            });
            if !g.message.is_empty() {
                ui.label(&g.message);
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(g.offset > 0, egui::Button::new("Previous"))
                    .clicked()
                {
                    next = Some(g.offset - PAGE as i32);
                }
                ui.label(format!("Page {}", g.offset / PAGE as i32 + 1));
                if ui.add_enabled(g.more, egui::Button::new("Next")).clicked() {
                    next = Some(g.offset + PAGE as i32);
                }
            });
            let side = ((ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.)
                .floor()
                .max(30.);
            egui::ScrollArea::vertical()
                .id_salt(g.offset)
                .max_height((area.height() - 220.).max(60.))
                .show(ui, |ui| {
                    for row in g.items.chunks(3) {
                        ui.horizontal(|ui| {
                            for (id, tex) in row {
                                let (rect, response) =
                                    ui.allocate_exact_size(egui::Vec2::splat(side), Sense::click());
                                if let Some(tex) = tex {
                                    let size = tex.resolution_vec2();
                                    let scale = side / size.max_elem();
                                    ui.painter().image(
                                        tex.id(),
                                        egui::Rect::from_center_size(rect.center(), size * scale),
                                        egui::Rect::from_min_max(
                                            egui::Pos2::ZERO,
                                            egui::pos2(1., 1.),
                                        ),
                                        Color32::WHITE,
                                    );
                                } else {
                                    ui.painter().text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        format!("Photo {id}"),
                                        egui::FontId::proportional(11.),
                                        Color32::WHITE,
                                    );
                                }
                                if response.clicked() {
                                    pick = Some(*id);
                                }
                            }
                        });
                    }
                });
        });
        if files || close || pick.is_some() {
            self.photo_grid_open = false;
            self.photos = Gallery::default();
            if !files {
                self.file_browser = None;
            }
            if let Some(id) = pick {
                self.file_transfer_in_progress = true;
                self.last_status = Some("Loading photo…".into());
                image_picker::launch_photo(&self.android_app, id);
            }
        } else if let Some(offset) = next {
            g.load(&self.android_app, ctx, offset);
        }
    }
}
