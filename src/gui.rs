use super::*;
use eframe::egui::{self, Color32, Rect, RichText, vec2};
use zeroize::{Zeroize, Zeroizing};
const BLUE: Color32 = Color32::from_rgb(16, 55, 104);
const TEAL: Color32 = Color32::from_rgb(0, 113, 109);

#[derive(Default)]
struct App {
    files: Vec<PathBuf>,
    current: usize,
    certificate: PathBuf,
    pass: Zeroizing<String>,
    page: u32,
    count: u32,
    preview: Option<egui::TextureHandle>,
    area: [f32; 4],
    occupied: Vec<[f32; 4]>,
    point: Option<(f32, f32)>,
    status: String,
    signers: String,
    hash: [u8; 32],
    zoom: f32,
}
impl App {
    fn open(&mut self, ctx: &egui::Context) -> Result<()> {
        self.preview = None;
        self.point = None;
        self.signers.clear();
        self.status.clear();
        let path = self.files.get(self.current).context("Elige un PDF")?;
        let bytes = fs::read(path)?;
        self.hash = openssl::sha::sha256(&bytes);
        let doc = Document::load_mem(&bytes)?;
        let pages = doc.get_pages();
        self.count = pages.len() as u32;
        let signatures = inspect(&doc, &bytes)?;
        self.signers = format!("{} firmas íntegras", signatures.len());
        for s in signatures {
            self.signers.push_str(&format!("\n• {}", s.signer));
        }
        let pid = *pages.get(&self.page).context("Página inexistente")?;
        self.area = bounds(&doc, pid)?;
        self.occupied.clear();
        for obj in array(&doc, doc.get_dictionary(pid)?, b"Annots")? {
            let a = doc.dereference(&obj)?.1.as_dict()?;
            if let Ok(rect) = a.get_deref(b"Rect", &doc) {
                let v = rect.as_array()?;
                if v.len() == 4 {
                    self.occupied.push([
                        v[0].as_float()?,
                        v[1].as_float()?,
                        v[2].as_float()?,
                        v[3].as_float()?,
                    ]);
                }
            }
        }
        let [l, b, r, t] = self.area;
        ensure!(r - l >= 205. && t - b >= 56., "Página demasiado pequeña");
        let pdf = hayro::Pdf::new(std::sync::Arc::new(bytes))
            .map_err(|_| anyhow::anyhow!("No se pudo mostrar el PDF"))?;
        let p = pdf
            .pages()
            .iter()
            .nth(self.page as usize - 1)
            .context("Página no disponible")?;
        let (w, h) = p.render_dimensions();
        ensure!(
            (w - (r - l)).abs() < 1. && (h - (t - b)).abs() < 1.,
            "El visor no coincide con las dimensiones del PDF"
        );
        let scale = 2.0f32.min(3000. / w.max(h));
        let img = hayro::render(
            p,
            &Default::default(),
            &hayro::RenderSettings {
                x_scale: scale,
                y_scale: scale,
                ..Default::default()
            },
        );
        let color = egui::ColorImage::from_rgba_premultiplied(
            [img.width() as usize, img.height() as usize],
            img.data_as_u8_slice(),
        );
        self.preview = Some(ctx.load_texture("Página", color, Default::default()));
        Ok(())
    }
    fn refresh(&mut self, ctx: &egui::Context) {
        if let Err(e) = self.open(ctx) {
            self.status = format!("{e:#}")
        }
    }
    fn add(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        for path in paths {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
            {
                if !self.files.contains(&path) {
                    self.files.push(path.clone())
                }
                self.current = self.files.iter().position(|p| p == &path).unwrap();
            }
        }
        self.page = 1;
        self.refresh(ctx)
    }
    fn process(&mut self, ctx: &egui::Context, signing: bool) -> Result<()> {
        let id = load_cert(&self.certificate, &self.pass)?;
        let c = id.cert.as_ref().context("Sin certificado")?;
        if !signing {
            self.status = format!(
                "{}\nEmisor {:?}\nDesde {}\nHasta {}\nClave privada comprobada",
                common_name(c)?,
                c.issuer_name(),
                c.not_before(),
                c.not_after()
            );
            return Ok(());
        }
        let (x, y) = self.point.context("Haz clic sobre la página")?;
        let path = &self.files[self.current];
        let raw = fs::read(path)?;
        ensure!(
            openssl::sha::sha256(&raw) == self.hash,
            "El archivo cambió. Vuelve a abrirlo."
        );
        let data = sign(raw, &id, self.page, x, y)?;
        let dest = save(path, &data)?;
        self.files.push(dest.clone());
        self.current = self.files.len() - 1;
        let result = self.open(ctx);
        self.status = format!(
            "Guardado en {}{}",
            dest.display(),
            result
                .err()
                .map(|e| format!("\nVista previa no disponible. {e}"))
                .unwrap_or_default()
        );
        Ok(())
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let paths: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !paths.is_empty() {
            self.add(ctx, paths)
        }
        egui::TopBottomPanel::top("head")
            .frame(egui::Frame::new().fill(BLUE).inner_margin(14))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("EduVirtual  /  Firmas")
                            .strong()
                            .size(21.)
                            .color(Color32::WHITE),
                    );
                    ui.label(RichText::new("    2.0  ·  Experimental").color(Color32::LIGHT_BLUE));
                });
            });
        egui::SidePanel::left("controls").exact_width(315.).resizable(false).show(ctx,|ui|{
 egui::ScrollArea::vertical().show(ui,|ui|{
 ui.spacing_mut().item_spacing=vec2(8.,9.);
 ui.add_space(5.);ui.heading("Documentos");
 if ui.button("Agregar PDF").clicked(){if let Some(p)=rfd::FileDialog::new().add_filter("PDF",&["pdf"]).pick_files(){self.add(ctx,p)}}
 ui.small("También puedes arrastrar varios archivos.");
 let mut selected=None;
 egui::ScrollArea::vertical().id_salt("archivos").max_height(105.).show(ui,|ui|{
 for (i,p) in self.files.iter().enumerate(){
 if ui.selectable_label(i==self.current,p.file_name().unwrap_or_default().to_string_lossy()).on_hover_text(p.display().to_string()).clicked(){selected=Some(i)}
 }});
 if let Some(i)=selected{self.current=i;self.page=1;self.refresh(ctx)}
 if !self.files.is_empty(){
 ui.horizontal(|ui|{
 if ui.button("Verificar de nuevo").clicked(){self.refresh(ctx)}
 if ui.button("Quitar").clicked(){self.files.remove(self.current);self.current=0;self.page=1;self.refresh(ctx)}
 });
 ui.colored_label(TEAL,&self.signers);
 if ui.button("Abrir con mi lector PDF").clicked(){
 let path=&self.files[self.current];
 if path.is_file() && path.extension().is_some_and(|e|e.eq_ignore_ascii_case("pdf")){
 if let Err(e)=std::process::Command::new("explorer.exe").arg(path).spawn(){self.status=e.to_string()}
 }
 }
 }
 ui.separator();ui.heading("Certificado");
 if ui.button("Seleccionar P12 o PFX").clicked(){
 if let Some(p)=rfd::FileDialog::new().add_filter("Certificado",&["p12","pfx"]).pick_file(){self.certificate=p;self.pass.zeroize()}
 }
 ui.label(self.certificate.file_name().unwrap_or_default().to_string_lossy());
 ui.add(egui::TextEdit::singleline(&mut *self.pass).password(true).hint_text("Contraseña").desired_width(290.));
 let info=ui.button("Consultar certificado").clicked();
 let go=ui.add_enabled(self.point.is_some() && self.certificate.is_file(),egui::Button::new(RichText::new("Firmar y guardar copia").color(Color32::WHITE).strong()).fill(TEAL).min_size(vec2(292.,39.))).clicked();
 if info||go{
 let result=self.process(ctx,go);self.pass.zeroize();
 if let Err(e)=result{self.status=format!("{e:#}")}
 }
 ui.label(&self.status);
 ui.separator();ui.small("Se comprueba la integridad criptográfica. La confianza del emisor y la revocación requieren verificación externa.");
 ui.hyperlink_to("Versiones en GitHub","https://github.com/PadillaC17/EduFirma/releases");
 });
 });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(229, 236, 243))
                    .inner_margin(12),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let prev = self.page;
                    if ui
                        .add_enabled(self.page > 1, egui::Button::new("◀"))
                        .clicked()
                    {
                        self.page -= 1
                    }
                    ui.label(format!("Página {} de {}", self.page, self.count));
                    if ui
                        .add_enabled(self.page < self.count, egui::Button::new("▶"))
                        .clicked()
                    {
                        self.page += 1
                    }
                    if prev != self.page {
                        self.refresh(ctx)
                    }
                    ui.add(egui::Slider::new(&mut self.zoom, 0.7..=2.0).text("Zoom"));
                });
                ui.add_space(6.);
                if let Some(tex) = &self.preview {
                    ui.label("Haz clic para fijar el sello. Otro clic cambia la posición.");
                    let [l, b, r, t] = self.area;
                    let scale = (ui.available_width() - 18.) / (r - l) * self.zoom;
                    egui::ScrollArea::both().show(ui, |ui| {
                        let size = vec2(r - l, t - b) * scale;
                        let res = ui.add(
                            egui::Image::new((tex.id(), size))
                                .fit_to_exact_size(size)
                                .bg_fill(Color32::WHITE)
                                .sense(egui::Sense::click()),
                        );
                        for &[x1, y1, x2, y2] in &self.occupied {
                            let rect = Rect::from_two_pos(
                                res.rect.min + vec2(x1 - l, t - y1) * scale,
                                res.rect.min + vec2(x2 - l, t - y2) * scale,
                            );
                            if rect.is_positive() {
                                ui.painter().rect_stroke(
                                    rect,
                                    2.,
                                    egui::Stroke::new(1.5, BLUE),
                                    egui::StrokeKind::Inside,
                                );
                                if rect.width() > 90. && rect.height() > 22. {
                                    ui.painter().text(
                                        rect.left_top(),
                                        egui::Align2::LEFT_TOP,
                                        "Área ocupada",
                                        egui::FontId::proportional(11.),
                                        BLUE,
                                    );
                                }
                            }
                        }
                        let hover = res.hover_pos().map(|p| {
                            (
                                (l + (p.x - res.rect.left()) / scale).clamp(l, r - 205.),
                                (t - (p.y - res.rect.top()) / scale - 56.).clamp(b, t - 56.),
                            )
                        });
                        if res.clicked() {
                            self.point = hover
                        }
                        if let Some((x, y)) = self.point.or(hover) {
                            let rect = Rect::from_min_size(
                                res.rect.min + vec2(x - l, t - y - 56.) * scale,
                                vec2(205., 56.) * scale,
                            );
                            ui.painter().rect_filled(
                                rect,
                                3.,
                                Color32::from_rgba_unmultiplied(0, 118, 122, 180),
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Firma digital",
                                egui::FontId::proportional(14.),
                                Color32::WHITE,
                            );
                        }
                    });
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.heading("Selecciona un PDF para ver sus firmas")
                    });
                }
            });
    }
}
pub fn run() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080., 660.])
            .with_min_inner_size([760., 500.]),
        ..Default::default()
    };
    eframe::run_native(
        "EduVirtual Firmas",
        opts,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            Ok(Box::new(App {
                page: 1,
                zoom: 1.,
                ..Default::default()
            }))
        }),
    )
}
