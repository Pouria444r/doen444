use super::*;
use std::sync::atomic::{AtomicU64, AtomicU8};
use std::sync::Arc;
pub struct Row {
    pub path: std::path::PathBuf,
    pub url: String,
    pub name: String,
    pub detail: String,
    pub size: Option<u64>,
    pub state: u8,
    pub http_target: Option<String>,
    pub response: Option<String>,
    pub progress: Arc<Progress>,
}
#[derive(Default)]
pub struct Progress {
    pub bytes: AtomicU64,
    pub phase: AtomicU8,
}
impl Row {
    pub fn redirect(&mut self, target: String, code: u16) {
        self.state = 7;
        self.detail = format!("{code} · Redirect to HTTP · {}", host(&target));
        self.http_target = Some(target);
    }
    pub fn from_job(job: &review::Job) -> Self {
        let name = name(&job.url);
        let source = job
            .url
            .split_once("://")
            .unwrap()
            .1
            .split(['/', '?', '#'])
            .next()
            .unwrap();
        let scheme = if job.url.starts_with("https://") {
            "HTTPS"
        } else {
            "HTTP • unencrypted"
        };
        Self {
            path: std::path::PathBuf::new(),
            url: job.url.clone(),
            name: name.clone(),
            detail: format!("{}   /   {source}   •   {scheme}", category(&name)),
            size: job.size,
            state: 0,
            http_target: None,
            response: None,
            progress: Arc::default(),
        }
    }
}
pub fn host(url: &str) -> &str {
    url.split_once("://")
        .map(|(_, tail)| tail.split(['/', '?', '#']).next().unwrap_or(""))
        .unwrap_or("")
}
pub static PREVIOUS: Mutex<Vec<Row>> = Mutex::new(Vec::new());

use egui::{Color32, Frame, RichText, Stroke, Ui, Vec2};
const INK: Color32 = Color32::from_rgb(55, 34, 32);
const MUTED: Color32 = Color32::from_rgb(103, 78, 72);
const ORANGE: Color32 = Color32::from_rgb(179, 55, 26);
const CATEGORIES: [&str; 8] = [
    "All files",
    "Video",
    "Images",
    "Audio",
    "Documents",
    "Archives",
    "Software",
    "Other",
];
const STATUS: [&str; 4] = ["All statuses", "Active", "Completed", "Unavailable"];
pub fn theme(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.visuals = egui::Visuals::light();
    style.visuals.override_text_color = Some(INK);
    style.visuals.selection.bg_fill = Color32::from_rgb(255, 195, 154);
    style.visuals.extreme_bg_color = Color32::from_rgb(255, 251, 246);
    style.spacing.item_spacing = egui::vec2(8., 8.);
    style.spacing.button_padding = egui::vec2(12., 7.);
    style.spacing.interact_size.y = 34.;
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(15.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(15.));
    ctx.set_global_style(style);
}
fn glass() -> Frame {
    Frame::new()
        .fill(Color32::from_white_alpha(174))
        .stroke(Stroke::new(1., Color32::from_white_alpha(235)))
        .corner_radius(17)
        .inner_margin(13)
}
fn button(ui: &mut Ui, name: &str, active: bool) -> bool {
    let title = RichText::new(name)
        .color(if active { Color32::WHITE } else { INK })
        .strong();
    let fill = if active {
        ORANGE
    } else {
        Color32::from_white_alpha(185)
    };
    ui.add(
        egui::Button::new(title)
            .fill(fill)
            .corner_radius(11)
            .stroke(Stroke::new(1., Color32::from_white_alpha(200))),
    )
    .clicked()
}
fn label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.).strong());
}
fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(MUTED).size(14.));
}
fn folder(ui: &mut Ui, path: &mut String) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(path).desired_width((ui.available_width() - 112.).max(80.)),
        );
        if button(ui, "Browse…", false) {
            browse(path);
        }
    });
}
fn network_title(label: &str, adapter: network::Adapter) -> String {
    format!(
        "{label}  ·  {}  ·  {}",
        adapter.ip,
        if adapter.physical {
            "Physical"
        } else {
            "Virtual"
        }
    )
}
impl App {
    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let icon = ui
                .ctx()
                .data(|data| data.get_temp::<egui::TextureHandle>(egui::Id::unique("brand")))
                .unwrap_or_else(|| {
                    let icon =
                        eframe::icon_data::from_png_bytes(include_bytes!("../logo.png")).unwrap();
                    let texture = ui.ctx().load_texture(
                        "doen444",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [icon.width as usize, icon.height as usize],
                            &icon.rgba,
                        ),
                        Default::default(),
                    );
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(egui::Id::unique("brand"), texture.clone())
                    });
                    texture
                });
            ui.image((icon.id(), egui::vec2(34., 34.)));
            ui.label(RichText::new("doen444").size(25.).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!self.busy, |ui| {
                    if button(ui, "Settings", self.page == Page::Settings) {
                        self.page = Page::Settings;
                        self.details = None;
                    }
                    if button(ui, "Downloads", self.page == Page::Queue) {
                        self.page = Page::Queue;
                        self.details = None;
                    }
                    if button(ui, "+ Add links", self.page == Page::Add) {
                        self.page = Page::Add;
                        self.details = None;
                    }
                });
            });
        });
        glass().show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(!self.busy,|ui|{
                ui.horizontal(|ui|{
                    label(ui,"Download network");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        if button(ui,if self.reserve{"Reserve: On"}else{"Reserve: Off"},self.reserve){
                            self.reserve=!self.reserve;
                            self.status=if self.reserve{"Reserve this adapter during downloads. Windows permission required."}else{"Reservation off"}.into();
                        }
                        if button(ui,if self.direct{"NoVPN: On"}else{"NoVPN: Off"},self.direct){
                            self.direct=!self.direct;
                            self.status=if self.direct{"Choose a physical adapter. No fallback."}else{"NoVPN off"}.into();
                        }
                        if button(ui,"Refresh",false){self.refresh();}
                    });
                });
                let selected=if self.missing{"Disconnected — select a network".into()}else{
                    self.networks.iter().find(|(_,a)|Some(*a)==self.selected).map(|(name,a)|network_title(name,*a)).unwrap_or_else(||"Automatic  ·  Windows default".into())
                };
                egui::ComboBox::from_id_salt("network").width(ui.available_width()-12.).selected_text(selected).show_ui(ui,|ui|{
                    if ui.selectable_label(!self.missing && self.selected.is_none(),"Automatic  ·  Windows default").clicked(){
                        self.selected=None;self.missing=false;self.direct=false;self.reserve=false;
                    }
                    for (name,adapter) in &self.networks{
                        if ui.selectable_label(Some(*adapter)==self.selected,network_title(name,*adapter)).clicked(){
                            self.selected=Some(*adapter);self.missing=false;
                            self.status="Selected network only. No fallback.".into();
                        }
                    }
                });
            });
        });
    }
    fn editor(&mut self, ui: &mut Ui) {
        glass().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(!self.busy, |ui| {
                ui.horizontal(|ui| {
                    label(ui, "Download links");
                    hint(ui, &format!("{} unique", links(&self.input).len()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, "Clear", false) {
                            self.input.clear();
                        }
                        if button(ui, "Paste & check", true) {
                            self.paste_and_check();
                        }
                    });
                });
                let size = ui.available_width();
                ui.add_sized(
                    [size, (ui.available_height() - 94.).max(65.)],
                    egui::TextEdit::multiline(&mut self.input)
                        .hint_text("Paste links here, one per line")
                        .desired_width(size),
                );
                label(ui, "Save to");
                folder(ui, &mut self.dir);
            });
        });
    }
    fn settings(&mut self, ui: &mut Ui) {
        glass().show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(!self.busy,|ui|{
                ui.horizontal(|ui|{
                    label(ui,"Parallel downloads");
                    egui::ComboBox::from_id_salt("workers").selected_text(self.workers.to_string()).show_ui(ui,|ui|{
                        for n in 1..=4{ui.selectable_value(&mut self.workers,n,n.to_string());}
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        if button(ui,"Update",true){
                            match self.network(){
                                Ok(adapter)=>{self.begin("Checking signed updates…");let tx=self.tx.clone();std::thread::spawn(move||{let _=tx.send(Event::Update(update_app::prepare(adapter)));});}
                                Err(error)=>self.status=error
                            }
                        }
                        hint(ui,concat!("Version ",env!("CARGO_PKG_VERSION")));
                    });
                });
                ui.separator();
                label(ui,"Find existing downloads");
                folder(ui,&mut self.scan_dir);
                ui.horizontal(|ui|{
                    if button(ui,"Scan folder",true){
                        self.begin("Scanning folder…");
                        let path=PathBuf::from(&self.scan_dir);
                        let tx=self.tx.clone();
                        std::thread::spawn(move||{let _=tx.send(Event::Scan(index::run(path)));});
                    }
                    if button(ui,"Clear index",false){index::clear();self.report.clear();self.status="Index cleared".into();}
                    hint(ui,&format!("{} unique names",index::count()));
                });
                hint(ui,"Checks file names only, including numbered parts in subfolders.");
                if !self.report.is_empty(){ui.label(&self.report);}
                ui.separator();
                label(ui,"Background downloads");
                hint(ui,if self.tray.as_ref().is_some_and(tray::Tray::available){"Close hides the window. Open or exit from the Windows notification area."}else{"Close minimizes the window to the taskbar."});
                ui.separator();
                label(ui,"Network options");
                hint(ui,"NoVPN selects a physical adapter. VPN policies can still block the connection.");
                hint(ui,"Reserve requests temporary Windows filtering rules. They expire with the batch.");
            });
        });
    }
    fn queue(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for (i, title) in CATEGORIES.iter().enumerate() {
                if button(ui, title, self.category == i) {
                    self.category = i;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (i, title) in STATUS.iter().enumerate() {
                if button(ui, title, self.filter == i) {
                    self.filter = i;
                }
            }
        });
        if self.plan.is_some() {
            let selected = self.rows.iter().filter(|r| matches!(r.state, 0 | 6));
            let size = selected
                .clone()
                .filter_map(|row| row.size)
                .fold(0u64, u64::saturating_add);
            let unknown = selected.filter(|row| row.size.is_none()).count();
            hint(
                ui,
                &format!(
                    "{} known  ·  {unknown} unknown  ·  {} free",
                    review::size_label(size),
                    review::size_label(self.plan.as_ref().unwrap().free)
                ),
            );
            hint(ui, &self.dir);
        }
        let mut count = 0;
        for (i, row) in self.rows.iter_mut().enumerate() {
            if self.category != 0 && category(&row.name) != CATEGORIES[self.category] {
                continue;
            }
            if self.filter != 0
                && row.state as usize != self.filter
                && !(self.filter == 1 && row.state == 4)
                && !(self.filter == 3 && row.state == 7)
            {
                continue;
            }
            count += 1;
            let phase = row.progress.phase.load(Ordering::Relaxed);
            let bytes = row.progress.bytes.load(Ordering::Relaxed);
            let state = match row.state {
                2 => "Saved",
                3 => "Unavailable",
                4 => "Checking…",
                5 => "Skipped",
                6 => "Keep both",
                7 => "HTTP redirect",
                _ if self.plan.is_some() || row.state == 0 => "Available",
                _ if phase == 2 => "Checking",
                _ if phase == 1 => "Downloading",
                _ => "Queued",
            };
            let size = row
                .size
                .map(review::size_label)
                .unwrap_or_else(|| "Unknown".into());
            glass().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 305.).max(100.);
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        ui.add(
                            egui::Label::new(RichText::new(&row.name).strong().size(16.))
                                .truncate(),
                        );
                        ui.add(
                            egui::Label::new(RichText::new(&row.detail).color(MUTED).size(14.))
                                .truncate(),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.plan.is_some() && matches!(row.state, 5 | 6) {
                            if button(
                                ui,
                                if row.state == 5 {
                                    "Download again"
                                } else {
                                    "Skip"
                                },
                                row.state == 6,
                            ) {
                                if row.state == 5 {
                                    row.state = 4;
                                    row.detail = "Checking source for a new copy…".into();
                                    let url = row.url.clone();
                                    let tx = self.tx.clone();
                                    let ip = self.plan.as_ref().unwrap().ip;
                                    std::thread::spawn(move || {
                                        let _ =
                                            tx.send(Event::Rechecked(i, review::probe(&url, ip)));
                                    });
                                } else {
                                    row.state = 5;
                                    row.detail = "Same name found. Skipped by default.".into();
                                }
                            }
                        } else if button(
                            ui,
                            if row.state == 7 {
                                "Review HTTP"
                            } else {
                                "Details"
                            },
                            row.state == 7,
                        ) {
                            self.details = Some(i);
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(state).strong().color(if row.state == 2 {
                                Color32::from_rgb(43, 106, 65)
                            } else {
                                ORANGE
                            }));
                            hint(ui, &size);
                        });
                    });
                });
                if phase == 1 && row.state == 1 {
                    if let Some(total) = row.size {
                        ui.add(
                            egui::ProgressBar::new(bytes as f32 / total.max(1) as f32)
                                .fill(ORANGE)
                                .show_percentage(),
                        );
                    } else {
                        hint(ui, &review::size_label(bytes));
                    }
                }
            });
        }
        if count == 0 {
            glass().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(22.);
                    label(ui, "No files in this view");
                    hint(ui, "Copy a link and click Paste & check.");
                    ui.add_space(22.);
                });
            });
        }
    }
    fn details_panel(&mut self, ui: &mut Ui, index: usize) {
        let Some(row) = self.rows.get_mut(index) else {
            self.details = None;
            return;
        };
        let destination = if row.path.as_os_str().is_empty() {
            Path::new(&self.dir)
                .join(category(&row.name))
                .join(&row.name)
        } else {
            row.path.clone()
        };
        glass().show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.horizontal(|ui|{
                label(ui,"File details");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if button(ui,"Back to downloads",false){self.details=None;}
                });
            });
            ui.separator();
            ui.label(RichText::new(&row.name).size(20.).strong());
            hint(ui,&format!("{}   ·   {}   ·   {}",category(&row.name),row.size.map(review::size_label).unwrap_or_else(||"Unknown size".into()),match row.state{1=>"In progress",2=>"Saved",3=>"Unavailable",4=>"Checking",5=>"Skipped",7=>"Approval needed",_=>"Available"}));
            ui.add_space(6.);
            label(ui,"Source");
            ui.label(format!("{}  ·  {}",if row.url.starts_with("https://"){"HTTPS"}else{"HTTP"},host(&row.url)));
            if let Some(response)=&row.response{hint(ui,response);}
            label(ui,"Destination");
            ui.label(destination.display().to_string());
            label(ui,"Status");
            ui.label(&row.detail);
            if row.state==1 {hint(ui,&format!("Received {}",review::size_label(row.progress.bytes.load(Ordering::Relaxed))));}
            if let Some(target)=row.http_target.as_ref().filter(|_|row.state==7){
                let target=target.clone();
                Frame::new().fill(Color32::from_rgb(255,230,202)).corner_radius(12).inner_margin(12).show(ui,|ui|{
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("This server redirects to an unencrypted connection").color(ORANGE).strong());
                    ui.label(format!("HTTP destination   ·   {}",host(&target)));
                    ui.label(target.split(['?','#']).next().unwrap_or("").to_string());
                    hint(ui,"The address and file can be read or changed in transit. This choice applies only to this file.");
                });
            }
        });
    }
    fn view(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let mut background = egui::Mesh::default();
        for (pos, color) in [
            (area.left_top(), [255, 216, 157]),
            (area.right_top(), [255, 153, 124]),
            (area.right_bottom(), [255, 224, 190]),
            (area.left_bottom(), [249, 177, 154]),
            (area.center(), [255, 242, 223]),
        ] {
            background.colored_vertex(pos, Color32::from_rgb(color[0], color[1], color[2]));
        }
        for i in 0..4 {
            background.add_triangle(i, (i + 1) % 4, 4);
        }
        ui.painter().add(egui::Shape::mesh(background));
        Frame::new().inner_margin(15).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            if self.details.is_none(){self.header(ui);} else {ui.horizontal(|ui|{ui.label(RichText::new("doen444").size(25.).strong());hint(ui,"Downloads   /   Details");});}
            let height = ui.available_height() - 74.;
            ui.allocate_ui(Vec2::new(ui.available_width(), height), |ui| {
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .id_salt(("content",self.details))
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.page {
                        Page::Add => self.editor(ui),
                        Page::Queue => if let Some(i)=self.details {self.details_panel(ui,i);}else{self.queue(ui)},
                        Page::Settings => self.settings(ui),
                    });
            });
            let footer = glass().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.page==Page::Settings && !self.busy && button(ui,"Exit doen444",false){self.exit(ui.ctx());}
                        if let Some(i)=self.details {
                            if let Some(plan)=&self.plan {
                                let row=&mut self.rows[i];
                                if row.state==7 && button(ui,"Check over HTTP",true) {
                                    let target=row.http_target.clone().unwrap();
                                    let ip=plan.ip;
                                    let tx=self.tx.clone();
                                    row.state=4;
                                    row.detail="Checking approved HTTP destination…".into();
                                    std::thread::spawn(move||{let _=tx.send(Event::Rechecked(i,review::probe(&target,ip)));});
                                }
                            }
                        }
                        if !self.busy
                            && self.page == Page::Queue && self.details.is_none()
                            && button(ui, "Paste & check", true)
                        {
                            self.paste_and_check();
                        }
                        if self.plan.is_some()
                            && self.rows.iter().any(|r| matches!(r.state, 0 | 6))
                            && !self.rows.iter().any(|r| r.state == 4)
                            && self.details.is_none() && button(ui, "Confirm download", true)
                        {
                            self.launch();
                        }
                        if self.busy
                            && !(self.plan.is_some() && self.rows.iter().any(|r| r.state == 4))
                            && !(self.details.is_some() && self.plan.is_some())
                            && button(ui, if self.plan.is_some() { "Back" } else { "Stop" }, false)
                        {
                            self.stop();
                        }
                        if !self.busy && self.page == Page::Add && button(ui, "Add & check", true) {
                            self.start();
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let status = if self.details.is_some_and(|i|self.rows[i].state==7) {"HTTP is unencrypted. Only continue if you trust this source.".into()}else if self.plan.is_some() {
                                let ready = self
                                    .rows
                                    .iter()
                                    .filter(|r| matches!(r.state, 0 | 6))
                                    .count();
                                let skipped = self.rows.iter().filter(|r| r.state == 5).count();
                                let failed = self
                                    .rows
                                    .iter()
                                    .filter(|r| matches!(r.state, 3 | 7))
                                    .count();
                                format!(
                                    "{ready} ready  ·  {skipped} skipped  ·  {failed} need attention"
                                )
                            } else {
                                self.status.clone()
                            };
                            ui.add(egui::Label::new(RichText::new(&status).color(INK)).truncate())
                                .on_hover_text(&status);
                        });
                    });
                });
            });
            debug_assert!(
                footer.response.rect.bottom() <= area.bottom() + 1.,
                "Footer clipped: {:?} / {:?}",
                footer.response.rect,
                area
            );
        });
    }
}
impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.background(ctx);
        self.poll(ctx);
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.view(ui);
    }
}
#[test]
fn responsive_pages() {
    let ctx = egui::Context::default();
    theme(&ctx);
    let mut app = App::new();
    app.rows = links("https://example.org/a.jpg https://example.org/movie.mp4")
        .iter()
        .map(|url| {
            Row::from_job(&review::Job {
                url: url.clone(),
                size: Some(1024),
                keep_both: false,
            })
        })
        .collect();
    app.rows[0].state = 5;
    app.rows[1].state = 3;
    for size in [[660., 460.], [940., 635.], [1280., 720.]] {
        for page in [Page::Add, Page::Queue, Page::Settings] {
            app.page = page;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.view(ui));
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            if page == Page::Queue {
                app.details = Some(0);
                app.rows[0].redirect("http://cdn.example.org/a.jpg".into(), 302);
                let mut detail = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())),
                        ..Default::default()
                    },
                    |ui| app.view(ui),
                );
                detail.textures_delta.clear();
                assert!(!detail.shapes.is_empty());
                app.details = None;
            }
        }
    }
}
