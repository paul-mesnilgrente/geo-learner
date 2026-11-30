//! Application : écran d'accueil (choix du mode et de la zone, progression) et écran de jeu.

mod explore;
mod gallery;
mod home;
mod locator;
mod menu;
mod progression;

use std::time::{Duration, Instant};

use geo_core::{Info, Mark, Matcher, Mode, Outcome, Quiz, RegionKind, World, Zone};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::canvas::Cache;
use iced::widget::{
    Column, Row, button, canvas, column, container, mouse_area, opaque, operation, progress_bar,
    row, scrollable, sensor, space, stack, text, text_input,
};
use iced::{Center, Color, Element, Fill, Size, Subscription, Task, Theme, Vector, keyboard, time};

use self::explore::Explorer;
use self::gallery::Gallery;
use self::locator::Locator;
use self::menu::Dialog;
use crate::ATLASES;
use crate::i18n::Lang;
use crate::icons::{Icon, icon};
use crate::map::{self, Camera, Flash, MapEvent, MapView, Projection, Transform};
use crate::progress::{self, Level, Progress, Session};
use crate::settings::Settings;
use crate::style;
use crate::tr;
use crate::voice;
use crate::words::{Words, capitalize};

const ANSWER_INPUT: &str = "answer";
const HOME_SCROLL: &str = "home";
/// Délai avant de valider un nom qui est aussi le début d'un autre (« Niger » / « Nigeria »).
const AMBIGUOUS_DELAY: Duration = Duration::from_millis(900);
const FEEDBACK_DURATION: Duration = Duration::from_millis(2600);
/// Taille minimale d'un pays à deviner, en part de la hauteur de la carte, pour qu'on le
/// reconnaisse sans zoomer (Slovénie, Belgique, Guinée-Bissau… sont en dessous sur le monde).
const TARGET_MIN_SHARE: f32 = 0.04;
/// Marges de la carte occupées par l'interface : invite (haut), boutons (droite),
/// barre de saisie (bas).
const SAFE_AREA: map::Insets = map::Insets {
    top: 90.0,
    right: 80.0,
    bottom: 150.0,
    left: 40.0,
};

/// Écran affiché hors partie : l'accueil (liste des quiz) ou la page d'un quiz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Quiz,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Retour à l'accueil.
    GoHome,
    /// Langue de l'interface choisie par l'utilisateur (gardée pour les lancements suivants).
    SetLanguage(Lang),
    /// Ouvre l'exploration de la carte (quiz et zone choisis), sans quiz.
    OpenExplore,
    CloseExplore,
    ExploreMap(MapEvent),
    /// Lieu choisi dans la liste : la carte s'y déplace.
    ExploreSelect(usize),
    /// Survol d'un nom de la liste.
    ExploreHover(Option<usize>),
    /// Zoom avant (`true`) ou arrière.
    ExploreZoom(bool),
    ExploreReset,
    /// Repères des dizaines (numéros des départements) affichés ou masqués.
    ExploreAnchors,
    /// Drapeau du lieu choisi montré en grand (`true`) ou refermé.
    ExploreFlag(bool),
    /// Menu d'aide de l'accueil ouvert ou refermé.
    Menu(bool),
    /// Défilement de l'accueil (décalage vertical) : le menu d'aide se referme.
    HomeScrolled(f32),
    /// Fenêtre du menu d'aide (à propos, raccourcis…) ouverte ou refermée.
    Dialog(Option<Dialog>),
    /// Lien ouvert dans le navigateur ou le client mail.
    OpenUrl(String),
    ExportProgress,
    /// Nom du fichier écrit (aucun si l'export est annulé), ou l'erreur.
    ProgressExported(Result<Option<String>, String>),
    ImportProgress,
    /// Contenu du fichier choisi (aucun si l'import est annulé).
    ProgressPicked(Option<Vec<u8>>),
    /// Galerie des drapeaux de la zone choisie (quiz des drapeaux).
    OpenGallery,
    CloseGallery,
    GalleryQuery(String),
    /// Drapeau d'un pays de la galerie montré en grand, ou refermé.
    GalleryFlag(Option<usize>),
    /// Ouvre la page d'un quiz (index dans `ATLASES`).
    OpenQuiz(usize),
    /// Ouvre la page d'un quiz réglée sur un mode et une zone (dernières parties).
    /// La zone est donnée par ses zones d'atlas (plusieurs pour une combinaison).
    OpenSeries(usize, Mode, Vec<usize>),
    /// Affiche toutes les parties de la série, ou seulement les plus récentes.
    ToggleAllRuns,
    /// Demande confirmation avant de supprimer une partie (index dans l'historique).
    AskDelete(usize),
    CancelDelete,
    /// Supprime une partie (index dans l'historique), après confirmation.
    DeleteRun(usize),
    UndoDelete,
    SelectMode(Mode),
    /// Choisit une zone seule ; la coche ou la décoche en mode « Combiner » ou avec Ctrl.
    SelectRegion(usize),
    /// Active ou désactive le mode « Combiner » des zones.
    Combine(bool),
    ToggleTimer,
    /// Active ou désactive la seconde chance des lieux ratés.
    ToggleSecondChance,
    /// « Tout citer » : cliquer d'abord sur un lieu, puis le nommer.
    ToggleClickFirst,
    /// Étiquettes de la carte de repère (numéros des départements, drapeaux).
    SetLabels(crate::settings::MapLabels),
    /// Mode « Pays → drapeau » : drapeau choisi (pays auquel il appartient).
    ChooseFlag(usize),
    /// Fin de partie : liste des réponses (`true`) ou carte.
    ShowAnswers(bool),
    /// Aperçu coloré par maîtrise (`true`) ou zone seule.
    ShowMastery(bool),
    /// Avancement affiché par continent (`true`) ou par sous-région.
    ByContinent(bool),
    /// Allonge (`true`) ou raccourcit la durée du minuteur.
    StepTimer(bool),
    ResetTimer,
    Start,
    Restart,
    /// Partie de révision limitée à ces lieux (zone et mode choisis), sans minuteur.
    Review(Vec<usize>),
    BackToMenu,
    Map(MapEvent),
    Input(String),
    Submit,
    Skip,
    GiveUp,
    ZoomIn,
    ZoomOut,
    ResetView,
    CloseSummary,
    /// Ferme la carte de situation d'un encart.
    CloseLocator,
    /// Événement de la carte de situation (déplacement, zoom).
    LocatorMap(MapEvent),
    /// Recentre la carte de situation sur les terres de l'encart.
    LocatorRecenter,
    Tick(Instant),
    Voice(voice::Event),
    ToggleMic,
    DownloadModel,
    Key(keyboard::Event),
    #[cfg(debug_assertions)]
    DevTick,
    #[cfg(debug_assertions)]
    DevShot(iced::window::Screenshot),
}

pub struct App {
    /// Langue de l'interface, des noms et de la voix.
    lang: Lang,
    /// Reconnaissance des noms, une par atlas (sans les numéros pour un quiz sans carte).
    /// Les numéros des départements n'y figurent pas : ils ne s'acceptent que dans le quiz des
    /// numéros (sinon taper 30, 31… suffirait à citer les départements de la zone 30–39).
    matchers: Vec<Matcher>,
    /// Reconnaissance des numéros seuls, pour les quiz sans carte (mode « Nom → numéro »).
    number_matchers: Vec<Option<Matcher>>,
    /// Atlas choisi (index dans `ATLASES`).
    atlas: usize,
    progress: Progress,
    settings: Settings,
    mode: Mode,
    /// Zone choisie : une zone de l'atlas, ou plusieurs combinées.
    zone: Zone,
    /// Mode « Combiner » : un clic sur une zone la coche ou la décoche.
    combine: bool,
    /// Touches de modification enfoncées (Ctrl+clic sur une zone : la combiner).
    modifiers: keyboard::Modifiers,
    screen: Screen,
    /// Toutes les parties de la série sont listées (sinon les plus récentes).
    all_runs: bool,
    /// Miniatures des quiz sur l'accueil (une par atlas).
    thumbnails: Vec<Preview>,
    /// Dernière partie supprimée et sa place dans l'historique, pour pouvoir l'annuler.
    deleted: Option<(usize, Session)>,
    /// Partie dont la suppression attend confirmation.
    confirm_delete: Option<usize>,
    game: Option<Game>,
    /// Exploration de la carte, sans quiz.
    explorer: Option<Explorer>,
    gallery: Option<Gallery>,
    /// Menu d'aide de l'accueil ouvert.
    menu: bool,
    dialog: Option<Dialog>,
    /// Dernier décalage connu de l'accueil (la liste signale aussi son premier affichage).
    home_offset: f32,
    /// Aperçu de la zone choisie, sur l'écran d'accueil.
    preview: Preview,
    /// Aperçu coloré par maîtrise (s'il y a déjà des parties) plutôt que la zone seule.
    show_mastery: bool,
    voice: Voice,
    #[cfg(debug_assertions)]
    dev_ticks: u32,
}

struct Voice {
    commands: Option<iced::futures::channel::mpsc::Sender<voice::Command>>,
    /// Le modèle vocal est installé (mis à jour après chaque téléchargement).
    installed: bool,
    state: voice::State,
    speaking: bool,
    /// Transcription provisoire de la phrase en cours.
    partial: String,
    /// Pays déjà entendus dans la phrase en cours.
    sentence: Vec<usize>,
    level: f32,
    /// `Stop` envoyé, l'écoute en cours n'est pas encore terminée.
    stopping: bool,
    /// Le micro se rallume dès la fin de l'écoute en cours (partie lancée pendant l'arrêt).
    resume: bool,
}

impl Voice {
    fn refresh_installed(&mut self, lang: Lang) {
        self.installed = voice::installed(lang);
    }

    fn active(&self) -> bool {
        matches!(self.state, voice::State::Listening | voice::State::Loading)
    }
}

struct Game {
    /// Langue des messages et des noms pendant la partie.
    lang: Lang,
    /// Atlas joué (index dans `ATLASES`) et ses données.
    atlas: usize,
    world: &'static World,
    zone: Zone,
    quiz: Quiz,
    projection: Projection,
    view: iced::Rectangle,
    camera: Camera,
    animation: Option<Animation>,
    /// L'utilisateur a déplacé la carte lui-même depuis le dernier cadrage automatique.
    manual_camera: bool,
    map_size: Size,
    hover: Option<map::Place>,
    cache: Cache,
    input: String,
    /// Réponse ambiguë en attente de validation.
    pending: Option<(usize, Instant)>,
    feedback: Option<Feedback>,
    flash: Option<(usize, Color, Instant, Duration)>,
    started: Instant,
    now: Instant,
    ended: Option<Instant>,
    /// Durée du minuteur, s'il est activé.
    limit: Option<Duration>,
    /// La partie s'est terminée faute de temps.
    timed_out: bool,
    /// Résumé affiché en fin de partie ; `new_record` indique un meilleur score.
    summary: bool,
    new_record: bool,
    /// Derniers pays joués (plus récent à la fin).
    history: Vec<usize>,
    /// Carte de situation d'un encart (outre-mer, Alaska…), ouverte par sa pastille.
    locator: Option<Locator>,
    /// Partie de révision : les lieux révisés, à rejouer tels quels avec « Rejouer ».
    review: Option<Vec<usize>>,
    /// Mode « Pays → drapeau » : drapeaux proposés pour la question en cours (pays), et la
    /// question à laquelle ils correspondent.
    choices: Vec<usize>,
    choices_for: Option<usize>,
    /// Fin de partie : liste des réponses affichée à la place de la carte (numéros, drapeaux).
    answers_list: bool,
    /// « Tout citer » en cliquant d'abord : le lieu choisi sur la carte, à nommer.
    click_first: bool,
    picked: Option<usize>,
}

/// Drapeaux proposés en mode « Pays → drapeau ».
const CHOICES: usize = 6;

/// Carte de l'écran d'accueil : la zone choisie, ses pays mis en évidence.
struct Preview {
    atlas: usize,
    world: &'static World,
    zone: Zone,
    projection: Projection,
    view: iced::Rectangle,
    /// Partie fictive dont les pays « à trouver » sont ceux de la zone.
    quiz: Quiz,
    cache: Cache,
    /// Carte de maîtrise affichée : niveau de chaque lieu dans le mode choisi.
    mastery: Option<Vec<Option<Level>>>,
    /// Ce dont dépend `mastery` (mode, affichage, parties) : recalculé quand ça change.
    mastery_key: Option<(Mode, bool, usize)>,
    /// Des lieux de la zone ont déjà été joués dans ce mode (choix Zone / Maîtrise proposé).
    has_mastery: bool,
}

impl Preview {
    fn new(atlas: usize, zone: Zone) -> Self {
        let world = &ATLASES[atlas];
        let members = zone.members.clone();
        Self {
            atlas,
            world,
            projection: Projection::new(world, zone.center),
            view: map::view_rect(zone.view, zone.center),
            zone,
            quiz: Quiz::new(Mode::Free, world.countries.len(), members, Vec::new()),
            cache: Cache::new(),
            mastery: None,
            mastery_key: None,
            has_mastery: false,
        }
    }

    fn view(&self, height: f32, lang: Lang) -> Element<'_, Message> {
        let map_view = MapView {
            lang,
            world: self.world,
            projection: &self.projection,
            view: self.view,
            camera: Camera::fit(self.view),
            quiz: &self.quiz,
            hover: None,
            target: None,
            flash: None,
            pulse: 0.0,
            reveal_all: false,
            clickable: false,
            preview: true,
            situation: None,
            explore: false,
            emphasis: &[],
            mastery: self.mastery.as_deref(),
            labels: crate::settings::MapLabels::None,
            cache: &self.cache,
        };
        let map: Element<'_, MapEvent> = canvas(map_view).width(Fill).height(Fill).into();
        container(map.map(Message::Map))
            .width(Fill)
            .height(height)
            .padding(2)
            .clip(true)
            .style(|_: &Theme| container::Style {
                background: Some(style::OCEAN.into()),
                border: iced::Border {
                    color: style::BORDER,
                    width: 1.0,
                    radius: 14.0.into(),
                },
                ..Default::default()
            })
            .into()
    }
}

struct Animation {
    from: Camera,
    to: Camera,
    start: Instant,
}

struct Feedback {
    text: String,
    color: Color,
    at: Instant,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let settings = Settings::load();
        let app = Self {
            lang: settings.lang(),
            matchers: ATLASES.iter().map(name_matcher).collect(),
            number_matchers: ATLASES
                .iter()
                .map(|a| a.info.numbers.then(|| Matcher::with_filter(a, has_digit)))
                .collect(),
            progress: Progress::load(),
            settings,
            mode: Mode::Free,
            atlas: 0,
            zone: ATLASES[0].zone(&[0]),
            combine: false,
            modifiers: keyboard::Modifiers::default(),
            screen: Screen::Home,
            all_runs: false,
            thumbnails: (0..ATLASES.len())
                .map(|i| Preview::new(i, ATLASES[i].zone(&[0])))
                .collect(),
            deleted: None,
            confirm_delete: None,
            game: None,
            explorer: None,
            gallery: None,
            menu: false,
            dialog: None,
            home_offset: 0.0,
            preview: Preview::new(0, ATLASES[0].zone(&[0])),
            show_mastery: true,
            voice: Voice {
                commands: None,
                installed: false,
                state: voice::State::Idle,
                speaking: false,
                partial: String::new(),
                sentence: Vec::new(),
                level: 0.0,
                stopping: false,
                resume: false,
            },
            #[cfg(debug_assertions)]
            dev_ticks: 0,
        };
        let mut app = app;
        app.voice.refresh_installed(app.lang);
        #[cfg(debug_assertions)]
        {
            // Saisie simulée (`type=…` dans GEO_DEMO), par le même chemin que le clavier.
            let demo = crate::dev::demo().unwrap_or_default();
            let app = app.with_demo();
            let mut task = demo
                .typed
                .into_iter()
                .fold(operation::focus(ANSWER_INPUT), |task, t| {
                    task.chain(Task::done(Message::Input(t)))
                });
            if demo.bottom {
                task = task.chain(operation::snap_to_end(HOME_SCROLL));
            }
            (app, task)
        }
        #[cfg(not(debug_assertions))]
        (app, Task::none())
    }

    #[cfg(debug_assertions)]
    fn with_demo(mut self) -> Self {
        let Some(demo) = crate::dev::demo() else {
            return self;
        };
        if let Some(atlas) = demo
            .atlas
            .as_deref()
            .and_then(|id| ATLASES.iter().position(|a| a.info.id == id))
        {
            self.atlas = atlas;
            self.zone = ATLASES[atlas].zone(&[0]);
            self.preview = Preview::new(atlas, self.zone.clone());
        }
        if let Some(lang) = demo.lang {
            self.lang = lang;
            self.voice.refresh_installed(lang);
        }
        // Les parties de démonstration ne sont pas enregistrées.
        self.progress = Progress::default();
        if let Some(mode) = demo.mode {
            self.mode = mode;
        }
        if let Some(zone) = demo
            .region
            .as_deref()
            .and_then(|r| self.world().zone_by_id(r))
        {
            self.preview = Preview::new(self.atlas, zone.clone());
            self.combine = zone.single().is_none();
            self.zone = zone;
        }
        // Un quiz, une zone ou une progression demandés : page du quiz plutôt que l'accueil.
        if !demo.home && (demo.atlas.is_some() || demo.region.is_some() || demo.progress.is_some())
        {
            self.screen = Screen::Quiz;
        }
        match demo.menu.as_deref() {
            Some("about") => self.dialog = Some(Dialog::About),
            Some("shortcuts") => self.dialog = Some(Dialog::Shortcuts),
            Some("report") => self.dialog = Some(Dialog::Report),
            Some(_) => self.menu = true,
            None => {}
        }
        // En mémoire seulement, comme le minuteur ci-dessous.
        self.settings.by_continent = demo.by_continent;
        if demo.timer.is_some() {
            // En mémoire seulement : les réglages ne sont enregistrés que sur action.
            self.settings.timer = true;
        }
        if let Some(count) = demo.progress {
            let world = self.world();
            let codes = |members: &[usize]| -> Vec<String> {
                members
                    .iter()
                    .map(|&c| world.countries[c].code.clone())
                    .collect()
            };
            let zone = &self.zone;
            let id = &world.info.id;
            for (mode, region, n) in [
                (Mode::Identify, 0, 3),
                (Mode::Free, 0, 2),
                (Mode::Locate, 1, 1),
            ] {
                let r = &world.regions[region];
                let codes = codes(&r.members);
                let runs = crate::dev::fake_runs(id, mode, &r.id, &codes, n);
                self.progress.sessions.extend(runs);
            }
            let runs =
                crate::dev::fake_runs(id, Mode::Free, &zone.id, &codes(&zone.members), count);
            self.progress.sessions.extend(runs);
            if demo.delete {
                let last = self.progress.sessions.len() - 1;
                let _ = self.update(Message::AskDelete(last));
                let _ = self.update(Message::DeleteRun(last));
            }
            if demo.confirm {
                let last = self.progress.sessions.len() - 1;
                let _ = self.update(Message::AskDelete(last));
            }
            // Exploration ouverte depuis l'aperçu, avec sa carte de maîtrise.
            if let Some(code) = &demo.explore {
                let _ = self.update(Message::OpenExplore);
                if let Some(explorer) = &mut self.explorer
                    && let Some(c) = explorer.find(code)
                {
                    explorer.on_map(MapEvent::Click(Some(c)));
                }
            }
            return self;
        }
        if let Some(query) = &demo.gallery {
            let mut gallery = Gallery::new(self.atlas, self.zone.clone(), self.lang);
            gallery.search(query.clone());
            // Avec `bigflag`, le drapeau du premier pays de `answers` est montré en grand.
            if demo.big_flag {
                gallery.big = demo.answers.first().and_then(|code| gallery.find(code));
            }
            self.gallery = Some(gallery);
            return self;
        }
        if let Some(code) = &demo.explore {
            let mut explorer = Explorer::new(self.atlas, self.zone.clone(), self.lang, None);
            if let Some(c) = explorer.find(code) {
                explorer.on_map(MapEvent::Click(Some(c)));
            }
            explorer.big_flag = demo.big_flag;
            self.explorer = Some(explorer);
            return self;
        }
        if demo.mode.is_none() {
            return self;
        }
        let mut game = Game::new(
            self.atlas,
            self.zone.clone(),
            self.mode,
            self.time_limit(),
            self.lang,
            Some(
                demo.review
                    .iter()
                    .filter_map(|code| self.world().countries.iter().position(|c| &c.code == code))
                    .collect::<Vec<usize>>(),
            )
            .filter(|r| !r.is_empty()),
        );
        if let Some(first) = demo
            .target
            .as_deref()
            .and_then(|code| self.world().countries.iter().position(|c| c.code == code))
        {
            let members = self.zone.members.clone();
            let mut order: Vec<usize> = members.iter().copied().filter(|&c| c != first).collect();
            order.insert(0, first);
            game.quiz = Quiz::new(self.mode, self.world().countries.len(), members, order);
        }
        game.quiz = game.quiz.with_second_chance(self.settings.second_chance);
        game.refresh_choices();
        if let Some(code) = &demo.click {
            game.click_first = game.quiz.mode() == Mode::Free;
            game.picked = self.world().countries.iter().position(|c| &c.code == code);
        }
        for code in &demo.answers {
            if let Some(c) = self.world().countries.iter().position(|c| &c.code == code) {
                // « Pays → drapeau » : le drapeau refusé doit faire partie des choix affichés.
                if !game.choices.contains(&c)
                    && let Some(slot) = game
                        .choices
                        .iter()
                        .position(|&o| Some(o) != game.choices_for)
                {
                    game.choices[slot] = c;
                }
                let outcome = game.quiz.submit(c);
                game.apply(outcome);
            }
        }
        for _ in 0..demo.skips {
            game.quiz.skip();
        }
        if let Some((lon, lat, zoom)) = demo.zoom {
            let [x, y] = geo_core::projection::project(lon, lat, self.zone.center);
            game.camera = Camera {
                center: iced::Point::new(x, y),
                zoom,
            };
        }
        if let Some(input) = demo.input {
            game.input = input;
        }
        if demo.listening {
            self.voice.state = voice::State::Listening;
            self.voice.speaking = true;
            self.voice.level = 0.4;
        }
        if let Some(seconds) = demo.timer {
            game.limit = Some(Duration::from_secs(seconds));
        }
        if let Some(seconds) = demo.elapsed {
            game.started -= Duration::from_secs(seconds);
        }
        if demo.give_up {
            game.quiz.give_up();
        }
        if let Some(inset) = demo.globe {
            game.locator = Locator::new(self.world(), inset, self.lang);
            if let (Some(locator), Some(t)) = (&mut game.locator, demo.flight) {
                locator.freeze(t);
            }
        }
        game.flash = None;
        self.game = Some(game);
        self.check_finished();
        if let Some(game) = &mut self.game {
            game.summary = demo.summary;
        }
        self
    }

    /// Atlas choisi sur l'écran d'accueil.
    fn world(&self) -> &'static World {
        &ATLASES[self.atlas]
    }

    /// Reconstruit l'aperçu si l'atlas ou la zone ont changé.
    fn refresh_preview(&mut self) {
        if self.preview.atlas != self.atlas || self.preview.zone.id != self.zone.id {
            self.preview = Preview::new(self.atlas, self.zone.clone());
        }
    }

    /// Carte de situation ouverte : celle de la partie, sinon celle de l'exploration.
    fn locator_mut(&mut self) -> Option<&mut Locator> {
        match &mut self.game {
            Some(game) => game.locator.as_mut(),
            None => self.explorer.as_mut()?.locator.as_mut(),
        }
    }

    /// Affiche la page du quiz choisi (atlas, mode et zone déjà réglés).
    fn open_quiz(&mut self) {
        let modes = modes(&self.world().info);
        if !modes.contains(&self.mode) {
            self.mode = modes[0];
        }
        self.screen = Screen::Quiz;
        self.clear_run_actions();
        self.refresh_preview();
    }

    /// Oublie la confirmation de suppression, l'annulation possible et la liste dépliée,
    /// qui ne valent que pour la série affichée.
    fn clear_run_actions(&mut self) {
        self.deleted = None;
        self.confirm_delete = None;
        self.all_runs = false;
    }

    pub fn title(&self) -> String {
        match &self.game {
            Some(game) => format!(
                "{} · {} — GeoLearner",
                game.zone.name.get(self.lang),
                mode_title(game.quiz.mode(), &game.world.info, self.lang)
            ),
            None if self.gallery.is_some() => tr!(
                self.lang,
                "Drapeaux · {} — GeoLearner",
                "Flags · {} — GeoLearner",
                self.zone.name.get(self.lang)
            ),
            None if self.explorer.is_some() => tr!(
                self.lang,
                "Explorer · {} — GeoLearner",
                "Explore · {} — GeoLearner",
                self.zone.name.get(self.lang)
            ),
            None => "GeoLearner".into(),
        }
    }

    pub fn theme(&self) -> Theme {
        style::theme()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            voice::subscription().map(Message::Voice),
            keyboard::listen().map(Message::Key),
        ];
        #[cfg(debug_assertions)]
        if crate::dev::shot_path().is_some() {
            subs.push(time::every(Duration::from_millis(400)).map(|_| Message::DevTick));
        }
        if let Some(game) = &self.game {
            // Les mouvements de caméra sont fluides (60 images par seconde) ; les effets plus
            // légers (pulsation, flash) se contentent d'environ 25 images par seconde.
            let effects = game.flash.is_some()
                || game.pending.is_some()
                || (game.quiz.mode() == Mode::Identify && game.quiz.target().is_some())
                || game.picked.is_some();
            if game.animation.is_some() || game.locator.as_ref().is_some_and(Locator::animating) {
                subs.push(time::every(Duration::from_millis(16)).map(Message::Tick));
            } else if effects {
                subs.push(time::every(Duration::from_millis(40)).map(Message::Tick));
            } else if game.ended.is_none() || game.feedback.is_some() {
                subs.push(time::every(Duration::from_millis(250)).map(Message::Tick));
            }
        } else if self.explorer.as_ref().is_some_and(Explorer::animating) {
            subs.push(time::every(Duration::from_millis(16)).map(Message::Tick));
        }
        Subscription::batch(subs)
    }

    // --- Mise à jour ---

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        self.sync_preview();
        task
    }

    /// Recalcule la carte de maîtrise de l'aperçu si le mode, l'affichage ou l'historique ont
    /// changé (le nouvel aperçu d'une zone part sans).
    fn sync_preview(&mut self) {
        let key = (self.mode, self.show_mastery, self.progress.sessions.len());
        if self.preview.mastery_key == Some(key) {
            return;
        }
        let world = self.preview.world;
        let mastery = self.progress.mastery(&world.info.id, self.mode);
        let levels: Vec<Option<Level>> = world
            .countries
            .iter()
            .map(|c| mastery.get(&c.code).map(|m| m.level))
            .collect();
        let zone = &self.preview.zone;
        self.preview.has_mastery = zone.members.iter().any(|&c| levels[c].is_some());
        self.preview.mastery = (self.show_mastery && self.preview.has_mastery).then_some(levels);
        self.preview.mastery_key = Some(key);
        self.preview.cache.clear();
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::OpenExplore => {
                self.sync_preview();
                self.explorer = Some(Explorer::new(
                    self.atlas,
                    self.zone.clone(),
                    self.lang,
                    self.preview.mastery.clone(),
                ));
            }
            Message::CloseExplore => self.explorer = None,
            Message::ExploreMap(event) => {
                if let Some(explorer) = &mut self.explorer {
                    explorer.on_map(event);
                }
            }
            Message::ExploreSelect(country) => {
                if let Some(explorer) = &mut self.explorer {
                    explorer.select(country);
                }
            }
            Message::ExploreHover(country) => {
                if let Some(explorer) = &mut self.explorer {
                    explorer.hover_list(country);
                }
            }
            Message::ExploreZoom(zoom_in) => {
                if let Some(explorer) = &mut self.explorer {
                    explorer.zoom(if zoom_in { 1.6 } else { 1.0 / 1.6 });
                }
            }
            Message::ExploreAnchors => {
                if let Some(explorer) = &mut self.explorer {
                    explorer.toggle_anchors();
                }
            }
            Message::ExploreReset => {
                if let Some(explorer) = &mut self.explorer {
                    explorer.reset();
                }
            }
            Message::ExploreFlag(open) => {
                if let Some(explorer) = &mut self.explorer {
                    explorer.big_flag = open;
                }
            }
            Message::Menu(open) => self.menu = open,
            Message::HomeScrolled(offset) => {
                if (offset - self.home_offset).abs() > 1.0 {
                    self.menu = false;
                }
                self.home_offset = offset;
            }
            Message::Dialog(dialog) => {
                self.menu = false;
                self.dialog = dialog;
            }
            Message::OpenUrl(url) => crate::links::open(&url),
            Message::ExportProgress => return self.export_progress(),
            Message::ProgressExported(result) => self.on_exported(result),
            Message::ImportProgress => return self.import_progress(),
            Message::ProgressPicked(bytes) => self.on_imported(bytes),
            Message::OpenGallery => {
                self.gallery = Some(Gallery::new(self.atlas, self.zone.clone(), self.lang));
            }
            Message::CloseGallery => self.gallery = None,
            Message::GalleryQuery(query) => {
                if let Some(gallery) = &mut self.gallery {
                    gallery.search(query);
                }
            }
            Message::GalleryFlag(country) => {
                if let Some(gallery) = &mut self.gallery {
                    gallery.big = country;
                }
            }
            Message::GoHome => {
                self.screen = Screen::Home;
                self.clear_run_actions();
                return operation::snap_to(HOME_SCROLL, operation::RelativeOffset::START);
            }
            Message::OpenQuiz(atlas) => {
                if atlas != self.atlas {
                    self.atlas = atlas;
                    self.zone = self.world().zone(&[0]);
                }
                // Le mode de l'étape conseillée (le premier si c'est « Découvrir »).
                self.mode = match self.recommended_step() {
                    Step::Play(mode) => mode,
                    Step::Discover => modes(&self.world().info)[0],
                };
                self.open_quiz();
                return operation::snap_to(HOME_SCROLL, operation::RelativeOffset::START);
            }
            Message::OpenSeries(atlas, mode, regions) => {
                self.atlas = atlas;
                self.mode = mode;
                self.zone = self.world().zone(&regions);
                self.combine = self.zone.single().is_none();
                self.open_quiz();
                return operation::snap_to(HOME_SCROLL, operation::RelativeOffset::START);
            }
            Message::ToggleAllRuns => self.all_runs = !self.all_runs,
            Message::AskDelete(index) => self.confirm_delete = Some(index),
            Message::CancelDelete => self.confirm_delete = None,
            Message::DeleteRun(index) => {
                if self.confirm_delete.take() == Some(index)
                    && let Some(session) = self.progress.remove(index)
                {
                    self.deleted = Some((index, session));
                }
            }
            Message::UndoDelete => {
                self.confirm_delete = None;
                if let Some((index, session)) = self.deleted.take() {
                    self.progress.restore(index, session);
                }
            }
            Message::SelectMode(mode) => {
                self.mode = mode;
                self.clear_run_actions();
            }
            Message::SelectRegion(region) => {
                let world = self.world();
                // Mode « Combiner » ou Ctrl+clic : cocher ou décocher la zone.
                if (self.combine || self.modifiers.command()) && world.combinable(region) {
                    self.zone = world.zone(&world.toggle_zone(&self.zone.regions, region));
                    self.clear_run_actions();
                    self.refresh_preview();
                    return Task::none();
                }
                // Un groupe qui couvre tout le quiz (« Par numéro ») n'est qu'un menu :
                // on choisit sa première zone.
                let zone = &world.regions[region];
                let region = match zone.kind {
                    RegionKind::Continent
                        if zone.members.len() == world.regions[0].members.len() =>
                    {
                        world
                            .regions
                            .iter()
                            .position(|r| r.parent == Some(region))
                            .unwrap_or(region)
                    }
                    _ => region,
                };
                self.zone = world.zone(&[region]);
                self.clear_run_actions();
                self.refresh_preview();
            }
            Message::ToggleTimer => self.settings.toggle_timer(),
            Message::ToggleSecondChance => self.settings.toggle_second_chance(),
            Message::ToggleClickFirst => self.settings.toggle_click_first(),
            Message::ShowMastery(show) => self.show_mastery = show,
            Message::Combine(on) => self.combine = on,
            Message::ByContinent(by_continent) => self.settings.set_by_continent(by_continent),
            Message::StepTimer(up) => {
                let zone = &self.zone;
                self.settings.step_duration(
                    &self.world().info.id,
                    self.mode,
                    &zone.id,
                    zone.members.len(),
                    up,
                );
            }
            Message::ResetTimer => {
                let zone = &self.zone;
                self.settings
                    .reset_duration(&self.world().info.id, self.mode, &zone.id);
            }
            Message::Start | Message::Restart | Message::Review(_) => {
                self.explorer = None;
                self.gallery = None;
                let mut review = None;
                if let Some(game) = &self.game {
                    self.atlas = game.atlas;
                    self.zone = game.zone.clone();
                    self.mode = game.quiz.mode();
                    if matches!(message, Message::Restart) {
                        review = game.review.clone();
                    }
                }
                if let Message::Review(members) = message {
                    review = Some(members);
                }
                let limit = if review.is_some() {
                    None
                } else {
                    self.time_limit()
                };
                let mut game = Game::new(
                    self.atlas,
                    self.zone.clone(),
                    self.mode,
                    limit,
                    self.lang,
                    review,
                );
                game.quiz = game.quiz.with_second_chance(self.settings.second_chance);
                game.click_first = game.quiz.mode() == Mode::Free && self.settings.click_first;
                self.game = Some(game);
                self.resume_mic();
                return operation::focus(ANSWER_INPUT);
            }
            Message::BackToMenu => {
                self.game = None;
                self.send_voice(voice::Command::Stop);
            }
            Message::Map(event) => return self.on_map(event),
            Message::Input(value) => self.on_input(value),
            Message::Submit => self.on_submit(),
            Message::Skip => {
                if let Some(game) = &mut self.game
                    && let Some(country) = game.quiz.skip()
                {
                    let name = place_label(game.world, country, game.lang);
                    game.say(
                        tr!(game.lang, "C'était : {name}", "It was: {name}"),
                        style::DANGER,
                    );
                    game.flash(country, style::DANGER, 1800);
                    game.history.push(country);
                    game.after_answer();
                    self.check_finished();
                }
            }
            Message::GiveUp => {
                if let Some(game) = &mut self.game {
                    game.quiz.give_up();
                    game.cache.clear();
                    self.check_finished();
                }
            }
            Message::ZoomIn | Message::ZoomOut | Message::ResetView => {
                if let Some(game) = &mut self.game {
                    let to = match message {
                        Message::ZoomIn => game.camera.zoom_at(game.view, game.map_size, 1.6, None),
                        Message::ZoomOut => {
                            game.camera
                                .zoom_at(game.view, game.map_size, 1.0 / 1.6, None)
                        }
                        _ => Camera::fit(game.view),
                    };
                    game.manual_camera = !matches!(message, Message::ResetView);
                    game.animate_to(to);
                }
                return operation::focus(ANSWER_INPUT);
            }
            Message::LocatorMap(event) => {
                if let Some(locator) = self.locator_mut() {
                    let refocus = matches!(event, MapEvent::Click(_) | MapEvent::DragEnded);
                    locator.on_map(event);
                    if refocus {
                        return operation::focus(ANSWER_INPUT);
                    }
                }
            }
            Message::LocatorRecenter => {
                if let Some(locator) = self.locator_mut() {
                    locator.recenter();
                }
                return operation::focus(ANSWER_INPUT);
            }
            Message::CloseLocator => {
                if let Some(game) = &mut self.game {
                    game.locator = None;
                } else if let Some(explorer) = &mut self.explorer {
                    explorer.locator = None;
                }
                return operation::focus(ANSWER_INPUT);
            }
            Message::CloseSummary => {
                if let Some(game) = &mut self.game {
                    game.summary = false;
                    game.answers_list = false;
                }
            }
            Message::ShowAnswers(list) => {
                if let Some(game) = &mut self.game {
                    game.summary = false;
                    game.answers_list = list;
                }
            }
            Message::SetLabels(labels) => {
                if let Some(game) = &mut self.game {
                    self.settings
                        .set_labels(&game.world.info.id, game.quiz.mode(), labels);
                    game.cache.clear();
                }
            }
            Message::ChooseFlag(country) => self.on_choose(country),
            Message::Tick(now) => self.on_tick(now),
            Message::Voice(event) => self.on_voice(event),
            Message::ToggleMic => self.toggle_mic(),
            Message::DownloadModel => self.send_voice(voice::Command::Download(self.lang)),
            Message::SetLanguage(lang) => {
                if lang != self.lang {
                    self.lang = lang;
                    self.settings.set_language(lang);
                    // Le modèle vocal dépend de la langue.
                    self.send_voice(voice::Command::Stop);
                    self.voice.refresh_installed(lang);
                }
            }
            Message::Key(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                use keyboard::key::Named;
                match key.as_ref() {
                    keyboard::Key::Character("m") if modifiers.command() => self.toggle_mic(),
                    keyboard::Key::Character("z") if modifiers.command() && self.game.is_none() => {
                        return self.update(Message::UndoDelete);
                    }
                    // Menu d'aide, depuis l'accueil.
                    keyboard::Key::Named(Named::F1)
                        if self.game.is_none()
                            && self.explorer.is_none()
                            && self.gallery.is_none()
                            && self.screen == Screen::Home =>
                    {
                        self.dialog = None;
                        self.menu = !self.menu;
                    }
                    keyboard::Key::Named(Named::Escape) if self.dialog.is_some() || self.menu => {
                        self.dialog = None;
                        self.menu = false;
                    }
                    keyboard::Key::Named(Named::Escape) => {
                        self.confirm_delete = None;
                        // Galerie : le drapeau agrandi d'abord, puis la galerie elle-même.
                        if self.game.is_none()
                            && let Some(gallery) = &mut self.gallery
                            && gallery.big.take().is_none()
                        {
                            self.gallery = None;
                        }
                        if self.game.is_none()
                            && let Some(explorer) = &mut self.explorer
                        {
                            // Le drapeau agrandi d'abord, puis la carte de situation, puis
                            // l'exploration elle-même.
                            if explorer.big_flag {
                                explorer.big_flag = false;
                            } else if explorer.locator.take().is_none() {
                                self.explorer = None;
                            }
                        }
                        if let Some(game) = &mut self.game {
                            game.locator = None;
                            game.summary = false;
                        }
                    }
                    _ => {}
                }
            }
            Message::Key(keyboard::Event::ModifiersChanged(modifiers)) => {
                self.modifiers = modifiers;
            }
            Message::Key(_) => {}
            #[cfg(debug_assertions)]
            Message::DevTick => {
                self.dev_ticks += 1;
                if self.dev_ticks == 6 {
                    return iced::window::latest()
                        .and_then(iced::window::screenshot)
                        .map(Message::DevShot);
                }
            }
            #[cfg(debug_assertions)]
            Message::DevShot(shot) => {
                if let Some(path) = crate::dev::shot_path() {
                    crate::dev::save(&shot, &path);
                }
                return iced::exit();
            }
        }
        Task::none()
    }

    fn on_map(&mut self, event: MapEvent) -> Task<Message> {
        let Some(game) = &mut self.game else {
            return Task::none();
        };
        match event {
            MapEvent::Camera(camera) => {
                game.animation = None;
                game.manual_camera = true;
                game.camera = camera;
                game.cache.clear();
            }
            MapEvent::Hover(hover) => game.hover = hover,
            MapEvent::Resized(size) => {
                let first = game.map_size == Size::ZERO;
                game.map_size = size;
                game.cache.clear();
                if first {
                    game.follow_target();
                }
            }
            MapEvent::Click(Some(country)) if game.map_answers() => {
                self.on_click(country);
            }
            MapEvent::Click(Some(country)) if game.click_first => game.pick(country),
            MapEvent::Globe(inset) => {
                // Un second clic sur la même pastille referme la carte.
                game.locator = match &game.locator {
                    Some(l) if l.inset == inset => None,
                    _ => Locator::new(game.world, inset, game.lang),
                };
            }
            MapEvent::Click(_) | MapEvent::DragEnded => {}
        }
        // Un clic sur la carte retire le focus du champ de saisie : on le lui rend.
        if matches!(
            event,
            MapEvent::Click(_) | MapEvent::DragEnded | MapEvent::Globe(_)
        ) {
            operation::focus(ANSWER_INPUT)
        } else {
            Task::none()
        }
    }

    fn on_click(&mut self, country: usize) {
        let Some(game) = &mut self.game else { return };
        let name = game.world.countries[country].name.get(game.lang);
        match game.quiz.mark(country) {
            None => {
                game.say(
                    tr!(
                        game.lang,
                        "{name} ne fait pas partie de la zone",
                        "{name} isn't in this area"
                    ),
                    style::MUTED,
                );
                return;
            }
            Some(Mark::Found { .. } | Mark::Missed) if game.quiz.target() != Some(country) => {
                game.flash(country, style::SURFACE_3, 900);
                return;
            }
            _ => {}
        }
        let outcome = game.quiz.submit(country);
        game.apply(outcome);
        self.check_finished();
    }

    fn on_input(&mut self, value: String) {
        let Some(game) = &mut self.game else { return };
        game.input = value;
        game.pending = None;
        let matcher = match &self.number_matchers[game.atlas] {
            Some(numbers) if game.quiz.mode() == Mode::Locate => numbers,
            _ => &self.matchers[game.atlas],
        };
        let Some(country) = matcher.lookup(&game.input) else {
            return;
        };
        match game.quiz.mode() {
            // Cliquer d'abord : comme « Nommer », tout nom reconnu est validé, juste ou faux.
            Mode::Free if game.click_first => {
                if matcher.can_extend(country) {
                    game.pending = Some((country, game.now));
                } else {
                    game.answer_picked(country);
                }
            }
            Mode::Free if game.quiz.mark(country) == Some(Mark::Pending) => {
                if is_prefix_of_other(game.world, &game.input, country, &game.quiz) {
                    game.pending = Some((country, game.now));
                } else {
                    let outcome = game.quiz.submit(country);
                    game.apply(outcome);
                }
            }
            // Une question à la fois (« Nom → numéro » aussi se tape) : tout nom reconnu est
            // validé, juste ou faux. Ne valider que les bonnes réponses trahirait les mauvaises.
            // Seul le texte tapé compte, jamais la cible : un nom qui peut encore s'allonger
            // (« Niger » → « Nigeria », « 1 » → « 13 ») attend une pause, qu'il soit juste ou non.
            Mode::Identify | Mode::Locate
                if game.quiz.mode() == Mode::Identify || game.world.info.numbers =>
            {
                if matcher.can_extend(country) {
                    game.pending = Some((country, game.now));
                } else {
                    let outcome = game.quiz.submit(country);
                    game.apply(outcome);
                }
            }
            _ => {}
        }
        self.check_finished();
    }

    fn on_submit(&mut self) {
        let Some(game) = &mut self.game else { return };
        if game.input.trim().is_empty() {
            return;
        }
        let matcher = match &self.number_matchers[game.atlas] {
            Some(numbers) if game.quiz.mode() == Mode::Locate => numbers,
            _ => &self.matchers[game.atlas],
        };
        let Some(country) = matcher.lookup(&game.input) else {
            let info = &game.world.info;
            let words = Words::of(info, game.lang);
            let typed = geo_core::normalize(&game.input);
            let message = match game
                .world
                .territories
                .iter()
                .find(|t| t.answers.contains(&typed))
            {
                // Sans dire à quel pays il appartient : ce serait un indice.
                Some(territory) => tr!(
                    game.lang,
                    "{} n'est pas {}",
                    "{} is not {}",
                    territory.name.get(game.lang),
                    words.a()
                ),
                None => tr!(
                    game.lang,
                    "« {} » : {} {}",
                    "“{}”: unknown {}{}",
                    game.input.trim(),
                    words.one(),
                    words.agree("inconnu", "")
                ),
            };
            game.say(message, style::MUTED);
            return;
        };
        let name = game.world.countries[country].name.get(game.lang).to_owned();
        match game.quiz.mode() {
            Mode::Free if game.click_first => game.answer_picked(country),
            Mode::Free => match game.quiz.mark(country) {
                Some(Mark::Pending) => {
                    let outcome = game.quiz.submit(country);
                    game.apply(outcome);
                }
                Some(_) => {
                    game.say(
                        tr!(game.lang, "Déjà trouvé : {name}", "Already found: {name}"),
                        style::WARNING,
                    );
                    game.flash(country, style::WARNING, 900);
                    game.input.clear();
                }
                None => game.say(
                    tr!(
                        game.lang,
                        "{name} ne fait pas partie de la zone",
                        "{name} isn't in this area"
                    ),
                    style::MUTED,
                ),
            },
            Mode::Identify => {
                let outcome = game.quiz.submit(country);
                game.apply(outcome);
            }
            Mode::Locate if game.world.info.numbers => {
                let outcome = game.quiz.submit(country);
                game.apply(outcome);
            }
            Mode::Locate | Mode::Choose => {}
        }
        game.pending = None;
        self.check_finished();
    }

    fn on_tick(&mut self, now: Instant) {
        if self.game.is_none()
            && let Some(explorer) = &mut self.explorer
        {
            explorer.tick(now);
        }
        let Some(game) = &mut self.game else { return };
        // Captures de développement : chronomètre figé pour un rendu reproductible.
        #[cfg(debug_assertions)]
        if crate::dev::shot_path().is_some() {
            game.started += now - game.now;
        }
        game.now = now;
        if let Some(locator) = &mut game.locator {
            locator.tick(now);
        }
        if let Some(animation) = &game.animation {
            let t = ((now - animation.start).as_secs_f32() / 0.45).min(1.0);
            let eased = 1.0 - (1.0 - t).powi(3);
            game.camera = animation.from.lerp(animation.to, eased);
            game.cache.clear();
            if t >= 1.0 {
                game.animation = None;
            }
        }
        if game.flash.is_some_and(|(_, _, at, d)| now - at > d) {
            game.flash = None;
        }
        if game
            .feedback
            .as_ref()
            .is_some_and(|f| now - f.at > FEEDBACK_DURATION)
        {
            game.feedback = None;
        }
        // Minuteur écoulé : la partie est validée telle quelle.
        if let Some(limit) = game.limit
            && game.ended.is_none()
            && now.saturating_duration_since(game.started) >= limit
        {
            game.timed_out = true;
            game.quiz.give_up();
            game.pending = None;
            self.check_finished();
            return;
        }
        if let Some((country, at)) = game.pending
            && now - at > AMBIGUOUS_DELAY
        {
            game.pending = None;
            let submit = match game.quiz.mode() {
                Mode::Free if game.click_first => {
                    if !game.input.is_empty() {
                        game.answer_picked(country);
                    }
                    false
                }
                Mode::Free => game.quiz.mark(country) == Some(Mark::Pending),
                // Le champ n'a pas changé entre-temps (une réponse dictée l'aurait vidé).
                _ => !game.input.is_empty(),
            };
            if submit {
                let outcome = game.quiz.submit(country);
                game.apply(outcome);
                self.check_finished();
            } else {
                self.check_finished();
            }
        }
    }

    fn on_voice(&mut self, event: voice::Event) {
        match event {
            voice::Event::Ready(sender) => self.voice.commands = Some(sender),
            voice::Event::State(state) => {
                if let voice::State::Error(e) = &state {
                    eprintln!("{e}");
                    // Sinon la même erreur reviendrait au début de chaque partie ; un
                    // téléchargement impossible n'est pas une erreur du micro.
                    if !matches!(self.voice.state, voice::State::Downloading(..)) {
                        self.settings.set_mic(false);
                    }
                }
                if state == voice::State::Idle {
                    self.voice.refresh_installed(self.lang);
                }
                let ended = matches!(state, voice::State::Idle | voice::State::Error(_));
                self.voice.state = state;
                if ended {
                    self.voice.stopping = false;
                    if std::mem::take(&mut self.voice.resume) {
                        self.resume_mic();
                    }
                }
            }
            voice::Event::Speaking(speaking) => self.voice.speaking = speaking,
            voice::Event::Partial(text) => self.voice.partial = text,
            voice::Event::Level(level) => self.voice.level = level,
            voice::Event::Heard {
                countries,
                text,
                done,
            } => self.on_heard(countries, &text, done),
        }
    }

    /// Pays reconnus à la voix, au fil de la phrase (`done` : phrase terminée).
    fn on_heard(&mut self, countries: Vec<usize>, text: &str, done: bool) {
        let Some(game) = &mut self.game else { return };
        let earlier = self.voice.sentence.len();
        self.voice.sentence.extend(&countries);
        match game.quiz.mode() {
            // Cliquer d'abord : comme « Nommer », une erreur n'est comptée qu'en fin de phrase.
            Mode::Free if game.click_first => match game.picked {
                Some(picked) if countries.contains(&picked) => {
                    game.answer_picked(picked);
                    self.voice.sentence.clear();
                }
                _ if done => {
                    if let Some(&guess) = self.voice.sentence.first() {
                        game.answer_picked(guess);
                    }
                }
                _ => {}
            },
            Mode::Free => {
                for country in countries {
                    let outcome = game.quiz.submit(country);
                    game.apply(outcome);
                }
            }
            // Une mauvaise réponse n'est comptée qu'en fin de phrase : la transcription
            // provisoire peut encore se corriger.
            Mode::Identify => match game.quiz.target() {
                Some(target) if countries.contains(&target) => {
                    let outcome = game.quiz.submit(target);
                    game.apply(outcome);
                    self.voice.sentence.clear();
                }
                _ if done => {
                    if let Some(&guess) = self.voice.sentence.first() {
                        let outcome = game.quiz.submit(guess);
                        game.apply(outcome);
                    }
                }
                _ => {}
            },
            Mode::Locate if !countries.is_empty() => game.say(
                tr!(
                    game.lang,
                    "Dans ce mode, il faut cliquer sur la carte",
                    "In this mode, click on the map"
                ),
                style::MUTED,
            ),
            Mode::Locate | Mode::Choose => {}
        }
        if done {
            if earlier == 0 && self.voice.sentence.is_empty() && !text.trim().is_empty() {
                game.say(
                    tr!(game.lang, "Entendu : « {} »", "Heard: “{}”", text.trim()),
                    style::MUTED,
                );
            }
            self.voice.sentence.clear();
        }
        self.check_finished();
    }

    /// Allume ou coupe le micro ; le choix vaut pour les parties suivantes.
    fn toggle_mic(&mut self) {
        self.voice.resume = false;
        if self.voice.active() {
            self.send_voice(voice::Command::Stop);
            self.settings.set_mic(false);
        } else if matches!(self.voice.state, voice::State::Downloading(..)) {
        } else if !self.voice.installed {
            self.send_voice(voice::Command::Download(self.lang));
        } else if let Some(game) = &self.game
            && voice_allowed(game)
        {
            let atlas = game.atlas;
            self.send_voice(voice::Command::Start(atlas, self.lang));
            self.settings.set_mic(true);
        }
    }

    /// Début de partie : rallume le micro si l'utilisateur l'avait laissé allumé. Localiser
    /// se joue en cliquant sur la carte : le micro y reste coupé.
    fn resume_mic(&mut self) {
        let Some(game) = &self.game else { return };
        if !self.settings.mic
            || !self.voice.installed
            || !voice_allowed(game)
            || game.quiz.mode() == Mode::Locate
        {
            return;
        }
        let atlas = game.atlas;
        if self.voice.stopping {
            self.voice.resume = true;
        } else if !self.voice.active() {
            self.send_voice(voice::Command::Start(atlas, self.lang));
        }
    }

    fn send_voice(&mut self, command: voice::Command) {
        if matches!(command, voice::Command::Stop) && self.voice.active() {
            self.voice.stopping = true;
        }
        if let Some(sender) = &mut self.voice.commands {
            let _ = sender.try_send(command);
        }
    }

    /// Enregistre la partie dès qu'elle est terminée.
    /// Mode « Pays → drapeau » : un drapeau proposé est choisi.
    fn on_choose(&mut self, country: usize) {
        let Some(game) = &mut self.game else { return };
        if game.quiz.mode() != Mode::Choose || game.quiz.wrong_guesses().contains(&country) {
            return;
        }
        let outcome = game.quiz.submit(country);
        game.apply(outcome);
        self.check_finished();
    }

    /// Étiquettes de la carte de repère pour cette partie.
    fn map_labels(&self, game: &Game) -> crate::settings::MapLabels {
        let choices = game.label_choices();
        if choices.is_empty() {
            return crate::settings::MapLabels::None;
        }
        self.settings
            .labels(&game.world.info.id, game.quiz.mode())
            .filter(|l| choices.contains(l))
            .unwrap_or_else(|| game.default_labels())
    }

    fn check_finished(&mut self) {
        let Some(game) = &mut self.game else { return };
        if !game.quiz.is_finished() || game.ended.is_some() {
            return;
        }
        game.ended = Some(game.now);
        game.summary = true;
        game.feedback = None;
        game.cache.clear();
        let quiz = &game.quiz;
        let region = &game.zone;
        let session = Session {
            atlas: game.world.info.id.clone(),
            when: progress::now(),
            mode: quiz.mode(),
            region: region.id.clone(),
            total: quiz.total() as u32,
            found: quiz.found() as u32,
            perfect: quiz.perfect() as u32,
            score: quiz.score(),
            seconds: game.elapsed().as_secs() as u32,
            missed: quiz
                .members()
                .iter()
                .filter(|&&c| quiz.mark(c) == Some(Mark::Missed))
                .map(|&c| game.world.countries[c].code.clone())
                .collect(),
            limit: game.limit.map(|d| d.as_secs() as u32),
            review: game.review.is_some(),
            answers: quiz
                .answers()
                .iter()
                .map(|a| progress::Attempt {
                    code: game.world.countries[a.country].code.clone(),
                    tries: a.tries,
                    ms: a.time.as_millis().min(u128::from(u32::MAX)) as u32,
                    wrong: a
                        .wrong
                        .iter()
                        .map(|&c| game.world.countries[c].code.clone())
                        .collect(),
                })
                .collect(),
        };
        game.new_record = match self
            .progress
            .best(&session.atlas, session.mode, &session.region)
        {
            _ if session.review => false,
            Some(best) => {
                session.score > best.score
                    || (session.score == best.score && session.seconds < best.seconds)
            }
            None => session.found > 0,
        };
        self.progress.record(session);
        self.send_voice(voice::Command::Stop);
    }

    // --- Vues ---

    pub fn view(&self) -> Element<'_, Message> {
        match (&self.game, &self.explorer, &self.gallery) {
            (Some(game), _, _) => self.game_view(game),
            (None, _, Some(gallery)) => gallery.view(),
            (None, Some(explorer), None) => explorer.view(),
            (None, None, None) => self.home_view(),
        }
    }

    fn home_view(&self) -> Element<'_, Message> {
        match self.screen {
            Screen::Home => match self.menu_layer() {
                Some(layer) => stack![self.home_page(), layer].into(),
                None => self.home_page(),
            },
            Screen::Quiz => self.quiz_page(),
        }
    }

    /// Page d'un quiz : mode, zone, lancement et progression ; aperçu et voix à droite.
    fn quiz_page(&self) -> Element<'_, Message> {
        let main = column![
            self.quiz_header(),
            self.play_main(),
            self.progress_section()
        ]
        .spacing(24)
        .width(Fill);
        let side = column![
            self.preview_card(),
            self.series_missed_card(),
            self.voice_card()
        ]
        .spacing(16)
        .width(320);
        let content = container(row![main, side].spacing(28))
            .padding(32)
            .max_width(1280);
        container(
            scrollable(container(content).center_x(Fill))
                .id(HOME_SCROLL)
                .height(Fill),
        )
        .style(style::page)
        .width(Fill)
        .height(Fill)
        .into()
    }

    /// Retour à l'accueil, titre du quiz et nombre de lieux.
    fn quiz_header(&self) -> Element<'_, Message> {
        let info = &self.world().info;
        column![
            button(
                row![
                    icon(Icon::Back, 14.0, style::MUTED),
                    text(tr!(self.lang, "Accueil", "Home"))
                        .size(13)
                        .color(style::MUTED)
                ]
                .spacing(6)
                .align_y(Center)
            )
            .padding([5, 10])
            .style(style::ghost)
            .on_press(Message::GoHome),
            row![
                text(info.title.get(self.lang))
                    .size(28)
                    .font(style::FONT_BOLD),
                container(
                    text(format!(
                        "{} {}",
                        self.world().countries.len(),
                        info.many.get(self.lang)
                    ))
                    .size(14)
                    .color(style::MUTED)
                )
                .padding(iced::Padding::ZERO.bottom(style::baseline_gap(28.0, 14.0))),
            ]
            .spacing(12)
            .align_y(iced::Alignment::End),
        ]
        .spacing(6)
        .into()
    }

    /// Mode, zone et lancement.
    /// Étape conseillée dans la zone choisie : découvrir tant qu'aucune partie de ce quiz n'est
    /// jouée ; ensuite, l'étape qui suit la plus avancée acquise (80 % des lieux de la zone
    /// acquis dans ce mode), même si celles d'avant ne le sont pas : « Tous les… » acquis
    /// conseille « Nommer », sans repasser par « Trouver ». Rien d'acquis : la première.
    fn recommended_step(&self) -> Step {
        let world = self.world();
        let info = &world.info;
        if !self.progress.sessions.iter().any(|s| s.atlas == info.id) {
            return Step::Discover;
        }
        let zone = &self.zone;
        let modes = modes(info);
        let acquired = |mode: Mode| {
            let mastery = self.progress.mastery(&info.id, mode);
            let known = zone
                .members
                .iter()
                .filter(|&&c| {
                    mastery
                        .get(&world.countries[c].code)
                        .is_some_and(|m| m.level == Level::Known)
                })
                .count();
            known as f32 >= STEP_KNOWN * zone.members.len() as f32
        };
        match modes.iter().rposition(|&mode| acquired(mode)) {
            Some(i) => Step::Play(modes[(i + 1).min(modes.len() - 1)]),
            None => Step::Play(modes[0]),
        }
    }

    /// Une étape du parcours : son numéro, « Conseillé » s'il y a lieu, son titre et ce qu'on y
    /// fait.
    fn step_card<'a>(
        &self,
        number: usize,
        title: String,
        description: String,
        recommended: bool,
        selected: bool,
        message: Message,
    ) -> Element<'a, Message> {
        let mut head = row![
            text(tr!(self.lang, "Étape {}", "Step {}", number))
                .size(11)
                .font(style::FONT_SEMIBOLD)
                .color(style::MUTED)
                .width(Fill)
        ]
        .align_y(Center);
        if recommended {
            head = head.push(
                container(
                    text(tr!(self.lang, "Conseillé", "Suggested"))
                        .size(11)
                        .font(style::FONT_SEMIBOLD)
                        .color(Color::WHITE),
                )
                .padding([2, 8])
                .style(|_: &Theme| container::Style {
                    background: Some(style::SUCCESS.into()),
                    border: iced::border::rounded(999),
                    ..Default::default()
                }),
            );
        }
        button(
            column![
                head,
                text(title).size(16).font(style::FONT_SEMIBOLD),
                text(description).size(13).color(style::MUTED),
            ]
            .spacing(6),
        )
        .padding(16)
        .width(Fill)
        .height(146)
        .style(style::option_card(selected))
        .on_press(message)
        .into()
    }

    fn play_main(&self) -> Element<'_, Message> {
        let words = Words::of(&self.world().info, self.lang);
        let info = &self.world().info;
        let recommended = self.recommended_step();
        // Découvrir : la galerie pour les drapeaux, la carte à explorer sinon.
        let discover = self.step_card(
            1,
            tr!(self.lang, "Découvrir", "Discover"),
            if info.flags {
                tr!(
                    self.lang,
                    "Parcourir la galerie : chaque drapeau avec son pays.",
                    "Browse the gallery: each flag with its country."
                )
            } else {
                tr!(
                    self.lang,
                    "Explorer la carte, sans quiz : chaque lieu avec son nom.",
                    "Explore the map, no quiz: each place with its name."
                )
            },
            recommended == Step::Discover,
            false,
            if info.flags {
                Message::OpenGallery
            } else {
                Message::OpenExplore
            },
        );
        let steps = modes(info).iter().enumerate().map(|(i, &mode)| {
            self.step_card(
                i + 2,
                mode_title(mode, info, self.lang),
                mode_description(mode, info, self.lang),
                recommended == Step::Play(mode),
                self.mode == mode,
                Message::SelectMode(mode),
            )
        });
        let modes = Row::with_children(std::iter::once(discover).chain(steps)).spacing(12);

        let selected = &self.zone;
        let world = self.world();
        let open_continent = world.open_continent(&selected.regions);
        let combine = self.combine;
        // En mode « Combiner », les zones de la sélection portent une coche (pas le continent
        // seulement ouvert sur ses sous-zones).
        let pill = |index: usize, label: &str, on: bool| -> Element<'_, Message> {
            let checked = combine && selected.regions.contains(&index) && world.combinable(index);
            let content: Element<'_, Message> = if checked {
                row![
                    icon(Icon::Check, 13.0, Color::WHITE),
                    text(label.to_owned()).size(14)
                ]
                .spacing(6)
                .align_y(Center)
                .into()
            } else {
                text(label.to_owned()).size(14).into()
            };
            let padding = iced::Padding::from([8, 16]);
            button(content)
                .padding(if checked { padding.left(12) } else { padding })
                .style(style::pill(on))
                .on_press(Message::SelectRegion(index))
                .into()
        };
        // Zone qui s'ouvre sur des sous-zones (« Métropole » et ses régions) : chevron.
        let has_subs = |index: usize| {
            world
                .regions
                .iter()
                .any(|r| r.parent == Some(index) && !r.hidden)
        };
        let opening = |index: usize, label: &str, on: bool| -> Element<'_, Message> {
            let color = if on { Color::WHITE } else { style::MUTED };
            let checked = combine && selected.regions.contains(&index) && world.combinable(index);
            let mut content = row![].spacing(6).align_y(Center);
            if checked {
                content = content.push(icon(Icon::Check, 13.0, Color::WHITE));
            }
            button(content.push(text(label.to_owned()).size(14)).push(icon(
                Icon::Chevron,
                12.0,
                color,
            )))
            .padding(
                iced::Padding::from([8, 16])
                    .right(12)
                    .left(if checked { 12 } else { 16 }),
            )
            .style(style::pill(on))
            .on_press(Message::SelectRegion(index))
            .into()
        };
        let chosen = |i: usize| selected.regions.contains(&i);
        let top = Row::with_children(
            world
                .regions
                .iter()
                .enumerate()
                .filter(|(_, r)| matches!(r.kind, RegionKind::World | RegionKind::Continent))
                .filter(|(_, r)| !r.hidden)
                // Le continent ouvert reste marqué quand une de ses zones est choisie.
                .map(|(i, r)| {
                    let on = chosen(i) || open_continent == Some(i);
                    if has_subs(i) {
                        opening(i, r.name.get(self.lang), on)
                    } else {
                        pill(i, r.name.get(self.lang), on)
                    }
                }),
        )
        .spacing(8)
        .wrap();
        // « Combiner » : cocher plusieurs zones du même niveau (Ctrl+clic pour une seule fois).
        let combine_toggle = button(
            row![
                icon(
                    Icon::Plus,
                    13.0,
                    if combine { Color::WHITE } else { style::MUTED }
                ),
                text(tr!(self.lang, "Combiner", "Combine")).size(13)
            ]
            .spacing(6)
            .align_y(Center),
        )
        .padding([5, 12])
        .style(style::pill(combine))
        .on_press(Message::Combine(!combine));
        let hint = if combine {
            tr!(
                self.lang,
                "Cochez plusieurs zones du même niveau",
                "Tick several areas of the same level"
            )
        } else {
            tr!(self.lang, "ou Ctrl+clic", "or Ctrl+click")
        };
        let title = row![
            container(section_title(&tr!(self.lang, "Zone", "Area"))).width(Fill),
            text(hint).size(12).color(style::MUTED),
            combine_toggle,
        ]
        .spacing(10)
        .align_y(Center);
        let mut zones = column![title, top].spacing(12);
        if let Some(continent) = open_continent {
            let subs = world
                .regions
                .iter()
                .enumerate()
                .filter(|(_, r)| r.parent == Some(continent) && !r.hidden)
                .map(|(i, r)| pill(i, r.name.get(self.lang), chosen(i)));
            // « Toute la zone » ferait doublon si le groupe couvre tout le quiz (« Par numéro »).
            let whole = !world.combinable(continent);
            let whole_zone = tr!(self.lang, "Toute la zone", "Whole area");
            // Pas de coche : c'est le continent entier, pas une zone de plus.
            let all = (!whole).then(|| {
                button(text(whole_zone.clone()).size(14))
                    .padding([8, 16])
                    .style(style::pill(selected.single() == Some(continent)))
                    .on_press(Message::SelectRegion(continent))
                    .into()
            });
            if subs.clone().count() > 0 {
                zones = zones.push(
                    container(
                        Row::with_children(all.into_iter().chain(subs))
                            .spacing(8)
                            .wrap(),
                    )
                    .padding([12, 14])
                    .style(|_: &Theme| container::Style {
                        background: Some(style::with_alpha(style::SURFACE_2, 0.5).into()),
                        border: iced::Border {
                            radius: 12.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                );
            }
        }

        let launch = container(
            row![
                column![
                    text(selected.name.get(self.lang))
                        .size(22)
                        .font(style::FONT_BOLD),
                    text(format!(
                        "{} · {} {}",
                        mode_title(self.mode, &self.world().info, self.lang),
                        selected.members.len(),
                        words.many()
                    ))
                    .size(14)
                    .color(style::MUTED),
                    row![
                        self.timer_setting(),
                        self.second_chance_setting(),
                        self.click_first_setting()
                    ]
                    .spacing(16)
                    .align_y(Center)
                    .wrap(),
                ]
                .spacing(4)
                .width(Fill),
                button(
                    row![
                        icon(Icon::Play, 16.0, Color::WHITE),
                        text(tr!(self.lang, "Commencer", "Start"))
                            .size(16)
                            .font(style::FONT_SEMIBOLD)
                    ]
                    .spacing(10)
                    .align_y(Center)
                )
                .padding([14, 26])
                .style(style::primary)
                .on_press(Message::Start),
            ]
            .align_y(Center)
            .spacing(16),
        )
        .padding(22)
        .style(style::card);

        column![
            column![
                row![
                    section_title(&tr!(
                        self.lang,
                        "Apprendre, étape par étape",
                        "Learn step by step"
                    )),
                    text(tr!(
                        self.lang,
                        "de la découverte à l'examen",
                        "from discovery to the final test"
                    ))
                    .size(12)
                    .color(style::MUTED),
                ]
                .spacing(10)
                .align_y(Center),
                modes
            ]
            .spacing(12),
            zones,
            launch,
        ]
        .spacing(24)
        .into()
    }

    /// Réglage du minuteur pour le mode et la zone choisis.
    fn timer_setting(&self) -> Element<'_, Message> {
        let zone = &self.zone;
        let on = self.settings.timer;
        let fg = if on { Color::WHITE } else { style::TEXT };
        let mut setting = row![
            button(
                row![
                    icon(Icon::Timer, 14.0, fg),
                    text(tr!(self.lang, "Minuteur", "Timer")).size(13)
                ]
                .spacing(6)
                .align_y(Center)
            )
            .padding([6, 12])
            .style(style::pill(on))
            .on_press(Message::ToggleTimer),
        ]
        .spacing(8)
        .align_y(Center);
        if on {
            let seconds = self.settings.duration(
                &self.world().info.id,
                self.mode,
                &zone.id,
                zone.members.len(),
            );
            let step = |i: Icon, message: Message| {
                button(container(icon(i, 12.0, style::TEXT)).center(Fill))
                    .width(26)
                    .height(26)
                    .padding(0)
                    .style(style::map_control)
                    .on_press(message)
            };
            setting = setting
                .push(step(Icon::Minus, Message::StepTimer(false)))
                .push(
                    text(clock(Duration::from_secs(u64::from(seconds))))
                        .size(15)
                        .font(style::FONT_SEMIBOLD),
                )
                .push(step(Icon::Plus, Message::StepTimer(true)));
            if self
                .settings
                .is_custom(&self.world().info.id, self.mode, &zone.id)
            {
                setting = setting.push(
                    button(text(tr!(self.lang, "Par défaut", "Default")).size(12))
                        .padding([4, 8])
                        .style(style::ghost)
                        .on_press(Message::ResetTimer),
                );
            }
        } else {
            setting = setting.push(
                text(tr!(self.lang, "désactivé", "off"))
                    .size(13)
                    .color(style::MUTED),
            );
        }
        container(setting)
            .padding(iced::Padding::ZERO.top(8))
            .into()
    }

    /// « Tout citer » : cliquer d'abord sur un lieu, puis le nommer (dans l'ordre qu'on veut,
    /// mais en reliant chaque nom à sa forme).
    fn click_first_setting(&self) -> Element<'_, Message> {
        if self.mode != Mode::Free {
            return space().into();
        }
        let on = self.settings.click_first;
        let fg = if on { Color::WHITE } else { style::TEXT };
        let mut setting = row![
            button(
                row![
                    icon(Icon::Target, 14.0, fg),
                    text(tr!(self.lang, "Cliquer d'abord", "Click first")).size(13)
                ]
                .spacing(6)
                .align_y(Center),
            )
            .padding([6, 12])
            .style(style::pill(on))
            .on_press(Message::ToggleClickFirst),
        ]
        .spacing(8)
        .align_y(Center);
        setting = setting.push(
            text(if on {
                tr!(
                    self.lang,
                    "cliquer un lieu, puis le nommer",
                    "click a place, then name it"
                )
            } else {
                tr!(self.lang, "désactivé", "off")
            })
            .size(13)
            .color(style::MUTED),
        );
        container(setting)
            .padding(iced::Padding::ZERO.top(8))
            .into()
    }

    /// Réglage de la seconde chance, pour les modes où une question est posée.
    fn second_chance_setting(&self) -> Element<'_, Message> {
        if self.mode == Mode::Free {
            return space().into();
        }
        let on = self.settings.second_chance;
        let fg = if on { Color::WHITE } else { style::TEXT };
        let mut setting = row![
            button(
                row![
                    icon(Icon::Refresh, 14.0, fg),
                    text(tr!(self.lang, "Seconde chance", "Second chance")).size(13)
                ]
                .spacing(6)
                .align_y(Center),
            )
            .padding([6, 12])
            .style(style::pill(on))
            .on_press(Message::ToggleSecondChance),
        ]
        .spacing(8)
        .align_y(Center);
        if !on {
            setting = setting.push(
                text(tr!(self.lang, "désactivée", "off"))
                    .size(13)
                    .color(style::MUTED),
            );
        }
        container(setting)
            .padding(iced::Padding::ZERO.top(8))
            .into()
    }

    /// Aperçu de la zone choisie : ses pays en bleu sur la carte.
    fn preview_card(&self) -> Element<'_, Message> {
        let zone = &self.zone;
        container(
            column![
                row![
                    text(tr!(self.lang, "Aperçu", "Preview"))
                        .size(16)
                        .font(style::FONT_SEMIBOLD)
                        .width(Fill),
                    // Zone seule ou maîtrise, dès qu'il y a des parties dans ce mode.
                    if self.preview.has_mastery {
                        let choice = |label: String, on: bool| {
                            button(text(label).size(12))
                                .padding([4, 10])
                                .style(style::pill(self.show_mastery == on))
                                .on_press(Message::ShowMastery(on))
                        };
                        Element::from(
                            row![
                                choice(tr!(self.lang, "Zone", "Area"), false),
                                choice(tr!(self.lang, "Maîtrise", "Mastery"), true),
                            ]
                            .spacing(4),
                        )
                    } else {
                        text(format!(
                            "{} {}",
                            zone.members.len(),
                            self.world().info.many.get(self.lang)
                        ))
                        .size(13)
                        .color(style::MUTED)
                        .into()
                    },
                ]
                .align_y(Center),
                // Un clic sur l'aperçu ouvre la carte à explorer, sans quiz.
                mouse_area(self.preview.view(200.0, self.lang))
                    .on_press(Message::OpenExplore)
                    .interaction(iced::mouse::Interaction::Pointer),
                button(
                    row![
                        icon(Icon::Globe, 14.0, style::TEXT),
                        text(tr!(self.lang, "Explorer la carte", "Explore the map")).size(13)
                    ]
                    .spacing(8)
                    .align_y(Center)
                )
                .padding([8, 12])
                .width(Fill)
                .style(style::secondary)
                .on_press(Message::OpenExplore),
            ]
            .push(self.world().info.flags.then(|| {
                // Quiz des drapeaux : tous ceux de la zone, avec leur nom, pour les apprendre.
                button(
                    row![
                        icon(Icon::Flag, 14.0, style::TEXT),
                        text(tr!(self.lang, "Voir les drapeaux", "See the flags")).size(13)
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .padding([8, 12])
                .width(Fill)
                .style(style::secondary)
                .on_press(Message::OpenGallery)
            }))
            .spacing(12),
        )
        .padding(18)
        .width(Fill)
        .style(style::card)
        .into()
    }

    fn voice_card(&self) -> Element<'_, Message> {
        let (status, color) = match &self.voice.state {
            voice::State::Downloading(p) => (
                tr!(
                    self.lang,
                    "Téléchargement… {}",
                    "Downloading… {}",
                    percent(self.lang, *p)
                ),
                style::MUTED,
            ),
            voice::State::Error(e) => (e.clone(), style::DANGER),
            voice::State::Listening => (
                tr!(self.lang, "Écoute en cours.", "Listening."),
                style::SUCCESS,
            ),
            _ if !self.voice.installed => (
                tr!(
                    self.lang,
                    "Le modèle de reconnaissance française ({} Mo) doit être téléchargé une fois. \
                     Tout se passe ensuite hors ligne.",
                    "The English speech model ({} MB) must be downloaded once. Everything then \
                     runs offline.",
                    voice::size_mb(self.lang)
                ),
                style::MUTED,
            ),
            _ => (
                tr!(
                    self.lang,
                    "Prête. En partie, cliquez sur le micro (ou Ctrl+M) et citez les noms à la \
                     suite.",
                    "Ready. During a game, click the microphone (or Ctrl+M) and say the names \
                     one after another."
                ),
                style::MUTED,
            ),
        };
        let mut body = column![
            row![
                icon(Icon::Mic, 18.0, style::TEXT),
                text(tr!(self.lang, "Saisie vocale", "Voice input"))
                    .size(16)
                    .font(style::FONT_SEMIBOLD)
            ]
            .spacing(8)
            .align_y(Center),
            text(status).size(13).color(color),
        ]
        .spacing(10);
        match &self.voice.state {
            voice::State::Downloading(p) => {
                body = body.push(
                    progress_bar(0.0..=1.0, *p)
                        .girth(6)
                        .style(style::progress(style::ACCENT)),
                );
            }
            _ if !self.voice.installed => {
                body = body.push(
                    button(
                        row![
                            icon(Icon::Download, 15.0, style::TEXT),
                            text(tr!(
                                self.lang,
                                "Télécharger le modèle ({} Mo)",
                                "Download the model ({} MB)",
                                voice::size_mb(self.lang)
                            ))
                            .size(14)
                        ]
                        .spacing(8)
                        .align_y(Center),
                    )
                    .padding([9, 14])
                    .style(style::secondary)
                    .on_press(Message::DownloadModel),
                );
            }
            _ => {}
        }
        container(body)
            .padding(18)
            .width(Fill)
            .style(style::card)
            .into()
    }

    fn game_view<'a>(&'a self, game: &'a Game) -> Element<'a, Message> {
        let main = if game.quiz.is_finished() && game.answers_list {
            self.card_area(game)
        } else {
            self.map_area(game)
        };
        let column = column![self.top_bar(game), row![main, self.sidebar(game)]];
        container(column)
            .style(style::page)
            .width(Fill)
            .height(Fill)
            .into()
    }

    /// Durée du minuteur pour le mode et la zone choisis, s'il est activé.
    fn time_limit(&self) -> Option<Duration> {
        let zone = &self.zone;
        self.settings.timer.then(|| {
            Duration::from_secs(u64::from(self.settings.duration(
                &self.world().info.id,
                self.mode,
                &zone.id,
                zone.members.len(),
            )))
        })
    }

    /// Chronomètre, ou compte à rebours qui vire à l'orange puis au rouge.
    fn clock_chip<'a>(&self, game: &Game) -> Element<'a, Message> {
        let (value, color) = match game.remaining() {
            Some(left) if !game.quiz.is_finished() => {
                // Arrondi à la seconde supérieure : « 00:00 » coïncide avec la fin.
                let shown =
                    Duration::from_secs(left.as_secs() + u64::from(left.subsec_nanos() > 0));
                let color = match left.as_secs() {
                    0..10 => style::DANGER,
                    10..60 => style::ORANGE,
                    _ => style::ACCENT,
                };
                (shown, color)
            }
            _ => (game.elapsed(), style::ACCENT),
        };
        let mut content = row![].spacing(6).align_y(Center);
        if game.limit.is_some() {
            content = content.push(icon(Icon::Timer, 14.0, style::lighten(color, 0.25)));
        }
        content = content.push(text(clock(value)).size(16).font(style::FONT_SEMIBOLD));
        container(content)
            .padding([6, 12])
            .style(style::chip(color))
            .into()
    }

    fn top_bar<'a>(&'a self, game: &'a Game) -> Element<'a, Message> {
        let quiz = &game.quiz;
        let counted = if quiz.mode() == Mode::Free {
            quiz.found()
        } else {
            quiz.done()
        };

        let mut actions = Row::new().spacing(8).align_y(Center);
        if quiz.is_finished() {
            actions = actions.push(
                button(
                    row![
                        icon(Icon::Refresh, 15.0, Color::WHITE),
                        text(tr!(self.lang, "Rejouer", "Play again")).size(14)
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .padding([9, 16])
                .style(style::primary)
                .on_press(Message::Restart),
            );
        } else {
            if quiz.mode() != Mode::Free {
                actions = actions.push(
                    button(
                        row![
                            icon(Icon::Skip, 14.0, style::TEXT),
                            text(tr!(self.lang, "Passer", "Skip")).size(14)
                        ]
                        .spacing(8)
                        .align_y(Center),
                    )
                    .padding([9, 14])
                    .style(style::secondary)
                    .on_press(Message::Skip),
                );
            }
            actions = actions.push(
                button(
                    row![
                        icon(Icon::Flag, 14.0, style::lighten(style::DANGER, 0.2)),
                        text(tr!(self.lang, "Abandonner", "Give up")).size(14)
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .padding([9, 14])
                .style(style::danger_soft)
                .on_press(Message::GiveUp),
            );
        }

        let bar = row![
            button(
                row![
                    icon(Icon::Back, 16.0, style::TEXT),
                    text(tr!(self.lang, "Menu", "Menu")).size(14)
                ]
                .spacing(8)
                .align_y(Center)
            )
            .padding([8, 12])
            .style(style::ghost)
            .on_press(Message::BackToMenu),
            column![
                text(game.title(self.lang))
                    .size(16)
                    .font(style::FONT_SEMIBOLD),
                text(mode_title(quiz.mode(), &game.world.info, self.lang))
                    .size(12)
                    .color(style::MUTED),
            ]
            .spacing(2),
            space::horizontal(),
            column![
                text(format!("{counted} / {}", quiz.total()))
                    .size(15)
                    .font(style::FONT_SEMIBOLD),
                progress_bar(0.0..=quiz.total() as f32, counted as f32)
                    .length(150)
                    .girth(5)
                    .style(style::progress(style::SUCCESS)),
            ]
            .spacing(6)
            .align_x(Horizontal::Right),
            self.clock_chip(game),
            actions,
        ]
        .spacing(18)
        .align_y(Center)
        .padding([10, 16]);
        container(bar).width(Fill).style(style::top_bar).into()
    }

    fn map_area<'a>(&'a self, game: &'a Game) -> Element<'a, Message> {
        let quiz = &game.quiz;
        let pulse = ((game.now - game.started).as_secs_f32() / 1.3).fract();
        let flash = game.flash.map(|(country, color, at, duration)| {
            let t = (game.now - at).as_secs_f32() / duration.as_secs_f32();
            Flash {
                country,
                color,
                strength: (1.0 - t.powi(3)).clamp(0.0, 1.0),
            }
        });
        let map_view = MapView {
            lang: self.lang,
            world: game.world,
            projection: &game.projection,
            view: game.view,
            camera: game.camera,
            quiz,
            hover: game.hover,
            target: quiz
                .target()
                .filter(|_| game.shows_target())
                .or(game.picked),
            flash,
            pulse,
            reveal_all: quiz.is_finished(),
            clickable: (game.map_answers() || game.click_first) && !quiz.is_finished(),
            preview: false,
            situation: None,
            explore: false,
            emphasis: &[],
            mastery: None,
            labels: self.map_labels(game),
            cache: &game.cache,
        };
        let map: Element<'a, MapEvent> = canvas(map_view).width(Fill).height(Fill).into();
        let map = sensor(
            container(map.map(Message::Map))
                .width(Fill)
                .height(Fill)
                .style(style::map_frame),
        )
        .on_show(|size| Message::Map(MapEvent::Resized(size)))
        .on_resize(|size| Message::Map(MapEvent::Resized(size)));

        let control = |i: Icon, message: Message| {
            button(container(icon(i, 18.0, style::TEXT)).center(Fill))
                .width(40)
                .height(40)
                .padding(0)
                .style(style::map_control)
                .on_press(message)
        };
        let controls = container(
            column![
                control(Icon::Plus, Message::ZoomIn),
                control(Icon::Minus, Message::ZoomOut),
                control(Icon::Target, Message::ResetView),
            ]
            .spacing(8),
        )
        .width(Fill)
        .height(Fill)
        .align_x(Horizontal::Right)
        .align_y(Vertical::Bottom)
        .padding(16);

        let mut layers = stack![map, controls];

        if let Some(prompt) = self.prompt(game) {
            layers = layers.push(
                container(prompt)
                    .width(Fill)
                    .align_x(Horizontal::Center)
                    .padding(18),
            );
        }
        if !quiz.is_finished() && quiz.mode() == Mode::Choose {
            layers = layers.push(
                container(self.choices_bar(game))
                    .width(Fill)
                    .height(Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Bottom)
                    .padding(22),
            );
        } else if !quiz.is_finished() && game.typed() {
            layers = layers.push(
                container(self.answer_bar(game))
                    .width(Fill)
                    .height(Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Bottom)
                    .padding(22),
            );
        } else if let Some(feedback) = &game.feedback {
            layers = layers.push(
                container(feedback_chip(feedback))
                    .width(Fill)
                    .height(Fill)
                    .align_x(Horizontal::Center)
                    .align_y(Vertical::Bottom)
                    .padding(28),
            );
        }
        if let Some(locator) = &game.locator {
            // À droite, sous l'invite : les encarts sont à gauche (France) ou en bas à gauche
            // (États-Unis) et les boutons de zoom en bas.
            layers = layers.push(
                container(opaque(locator.view()))
                    .width(Fill)
                    .align_x(Horizontal::Right)
                    .padding(iced::Padding::from(16).top(SAFE_AREA.top)),
            );
        }
        if quiz.is_finished() && game.summary {
            layers = layers.push(self.summary(game));
        }
        layers.width(Fill).height(Fill).into()
    }

    /// Fin de partie (numéros, drapeaux) : toutes les réponses en liste, ratées en rouge.
    fn card_area<'a>(&'a self, game: &'a Game) -> Element<'a, Message> {
        let quiz = &game.quiz;
        let flags = game.world.info.flags;
        let chips = quiz.members().iter().map(|&c| {
            let color = map::mark_color(quiz.mark(c));
            let label = container(text(place_label(game.world, c, self.lang)).size(13))
                .padding([5, 12])
                .style(style::chip(color));
            match crate::flags::find(&game.world.countries[c].code).filter(|_| flags) {
                // Drapeau au-dessus de son pays.
                Some(flag) => column![
                    container(crate::flags::view(flag, 120.0, 72.0))
                        .center_x(120)
                        .center_y(72),
                    label
                ]
                .spacing(6)
                .width(150)
                .align_x(Center)
                .into(),
                None => label.into(),
            }
        });
        let list = scrollable(
            container(
                column![
                    row![
                        text(tr!(self.lang, "Réponses", "Answers"))
                            .size(18)
                            .font(style::FONT_SEMIBOLD)
                            .width(Fill),
                        button(text(tr!(self.lang, "Voir la carte", "See the map")).size(14))
                            .padding([8, 14])
                            .style(style::secondary)
                            .on_press(Message::ShowAnswers(false)),
                    ]
                    .align_y(Center),
                    Row::with_children(chips)
                        .spacing(if flags { 12 } else { 6 })
                        .wrap()
                        .vertical_spacing(if flags { 14 } else { 6 }),
                ]
                .spacing(14),
            )
            .padding(32)
            .max_width(960),
        );
        container(container(list).center(Fill).padding(24))
            .width(Fill)
            .height(Fill)
            .style(style::page)
            .into()
    }

    fn prompt<'a>(&'a self, game: &'a Game) -> Option<Element<'a, Message>> {
        let quiz = &game.quiz;
        // Cliquer d'abord : la question suit le lieu choisi.
        if game.click_first && !quiz.is_finished() {
            let words = Words::of(&game.world.info, self.lang);
            let ask = match game.picked {
                Some(_) => text(words.which_is_this())
                    .size(18)
                    .font(style::FONT_SEMIBOLD),
                None => text(tr!(
                    self.lang,
                    "Cliquez sur {} de la carte",
                    "Click {} on the map",
                    words.a()
                ))
                .size(16)
                .color(style::MUTED),
            };
            return Some(
                container(ask)
                    .padding([12, 28])
                    .style(style::floating)
                    .into(),
            );
        }
        let target = quiz.target()?;
        let tries = quiz.wrong_tries();
        let flag = crate::flags::find(&game.world.countries[target].code)
            .filter(|_| game.world.info.flags);
        let info = &game.world.info;
        let place = &game.world.countries[target];
        let mut content = match quiz.mode() {
            Mode::Identify if info.numbers => column![
                text(Words::of(info, self.lang).which_has_number())
                    .size(13)
                    .color(style::MUTED),
                text(crate::number_of(place).unwrap_or_default())
                    .size(40)
                    .font(style::FONT_BOLD),
            ],
            Mode::Identify if let Some(flag) = flag => column![
                text(Words::of(info, self.lang).which_is_this())
                    .size(13)
                    .color(style::MUTED),
                container(crate::flags::view(flag, 168.0, 104.0)).padding([6, 0]),
            ],
            Mode::Locate if info.numbers => column![
                text(tr!(
                    self.lang,
                    "Quel est le numéro de…",
                    "What is the number of…"
                ))
                .size(13)
                .color(style::MUTED),
                text(place.name.get(self.lang))
                    .size(26)
                    .font(style::FONT_BOLD),
            ],
            Mode::Choose => column![
                text(tr!(
                    self.lang,
                    "Quel est le drapeau de…",
                    "Which flag belongs to…"
                ))
                .size(13)
                .color(style::MUTED),
                text(place.name.get(self.lang))
                    .size(26)
                    .font(style::FONT_BOLD),
            ],
            Mode::Locate if let Some(flag) = flag => column![
                text(tr!(
                    self.lang,
                    "Où se trouve le pays de ce drapeau ?",
                    "Where is this flag's country?"
                ))
                .size(13)
                .color(style::MUTED),
                container(crate::flags::view(flag, 168.0, 104.0)).padding([6, 0]),
            ],
            Mode::Locate => column![
                text(tr!(self.lang, "Où se trouve…", "Where is…"))
                    .size(13)
                    .color(style::MUTED),
                text(game.world.countries[target].name.get(self.lang))
                    .size(26)
                    .font(style::FONT_BOLD),
            ],
            Mode::Identify => column![
                text(Words::of(&game.world.info, self.lang).which_is_this())
                    .size(18)
                    .font(style::FONT_SEMIBOLD)
            ],
            Mode::Free => return None,
        };
        if tries > 0 {
            content = content.push(
                text(tr!(
                    self.lang,
                    "Essai {} sur {}",
                    "Try {} of {}",
                    tries + 1,
                    geo_core::quiz::MAX_TRIES
                ))
                .size(12)
                .color(style::ORANGE),
            );
        }
        if quiz.retrying() {
            content = content.push(second_chance(self.lang));
        }
        Some(
            container(content.align_x(Horizontal::Center).spacing(2))
                .padding([12, 28])
                .style(style::floating)
                .into(),
        )
    }

    /// Mode « Pays → drapeau » : les drapeaux proposés ; ceux déjà refusés sont voilés.
    fn choices_bar<'a>(&'a self, game: &'a Game) -> Element<'a, Message> {
        const W: f32 = 116.0;
        const H: f32 = 72.0;
        let wrong = game.quiz.wrong_guesses();
        let flags = game.choices.iter().filter_map(|&c| {
            let flag = crate::flags::find(&game.world.countries[c].code)?;
            let refused = wrong.contains(&c);
            let mut tile = stack![
                container(crate::flags::view(flag, W, H))
                    .center_x(W)
                    .center_y(H)
            ];
            if refused {
                // Drapeau écarté : voilé, avec le nom de son pays par-dessus (on apprend en se
                // trompant). Le voile garde la taille de la tuile : rien ne bouge.
                tile = tile.push(
                    container(
                        text(game.world.countries[c].name.get(self.lang))
                            .size(12)
                            .font(style::FONT_SEMIBOLD)
                            .color(style::DANGER)
                            .center(),
                    )
                    .center_x(W)
                    .center_y(H)
                    .padding(4)
                    .style(|_: &iced::Theme| container::Style {
                        background: Some(style::with_alpha(style::SURFACE, 0.92).into()),
                        ..Default::default()
                    }),
                );
            }
            let mut b = button(tile).padding(8).style(style::option_card(false));
            if !refused {
                b = b.on_press(Message::ChooseFlag(c));
            }
            Some(b.into())
        });
        let card = container(Row::with_children(flags).spacing(10).align_y(Center))
            .padding(14)
            .style(style::floating);
        // Le message s'affiche au-dessus, dans une place réservée : les drapeaux ne bougent pas
        // quand il apparaît ou disparaît (comme pour le champ de réponse).
        let feedback: Element<'a, Message> = match &game.feedback {
            Some(feedback) => feedback_chip(feedback),
            None => space().into(),
        };
        column![
            container(feedback).height(34).align_y(Vertical::Bottom),
            card
        ]
        .spacing(8)
        .align_x(Center)
        .into()
    }

    fn answer_bar<'a>(&'a self, game: &'a Game) -> Element<'a, Message> {
        let listening = self.voice.active();
        let mic_color = if listening { Color::WHITE } else { style::TEXT };
        let mic = button(container(icon(Icon::Mic, 20.0, mic_color)).center(Fill))
            .width(46)
            .height(46)
            .padding(0)
            .style(style::mic(listening))
            .on_press(Message::ToggleMic);
        let words = Words::of(&game.world.info, self.lang);
        let numbers = game.world.info.numbers;
        let placeholder = match game.quiz.mode() {
            Mode::Locate if numbers => tr!(self.lang, "Numéro {}…", "Number {}…", words.of_the()),
            Mode::Identify | Mode::Choose if numbers || game.world.info.flags => {
                tr!(self.lang, "Nom {}…", "Name {}…", words.of_the())
            }
            Mode::Identify => match self.lang {
                Lang::Fr => format!("Nom {} en surbrillance…", words.of_the()),
                Lang::En => format!("Name the highlighted {}…", words.one()),
            },
            Mode::Free if game.click_first => match (game.picked, self.lang) {
                (Some(_), Lang::Fr) => format!("Nom {} choisi…", words.of_the()),
                (Some(_), Lang::En) => format!("Name the selected {}…", words.one()),
                (None, _) => tr!(
                    self.lang,
                    "Cliquez d'abord sur la carte…",
                    "Click on the map first…"
                ),
            },
            _ => tr!(self.lang, "Nom {}…", "Name {}…", words.of_a()),
        };
        let flash_border = game
            .feedback
            .as_ref()
            .filter(|f| game.now - f.at < Duration::from_millis(500))
            .map(|f| f.color);
        let input = text_input(&placeholder, &game.input)
            .id(ANSWER_INPUT)
            .on_input(Message::Input)
            .on_submit(Message::Submit)
            .size(18)
            .padding([12, 16])
            .style(style::answer_input(flash_border));

        // Les numéros se tapent : pas de micro pour « Nom → numéro ».
        let field: Element<'a, Message> = if voice_allowed(game) {
            row![mic, input].spacing(12).align_y(Center).into()
        } else {
            input.into()
        };
        let mut body = column![field].spacing(10);

        let status: Option<Element<'a, Message>> = match &self.voice.state {
            voice::State::Loading => Some(
                text(tr!(
                    self.lang,
                    "Chargement du modèle vocal…",
                    "Loading the voice model…"
                ))
                .size(13)
                .color(style::MUTED)
                .into(),
            ),
            voice::State::Listening => {
                let heard = if !self.voice.partial.is_empty() {
                    tr!(self.lang, "« {} »", "“{}”", self.voice.partial)
                } else if self.voice.speaking {
                    tr!(self.lang, "Parole détectée…", "Speech detected…")
                } else {
                    tr!(
                        self.lang,
                        "Je vous écoute — citez les noms à la suite",
                        "Listening — say the names one after another"
                    )
                };
                Some(
                    row![
                        progress_bar(0.0..=1.0, self.voice.level)
                            .length(60)
                            .girth(4)
                            .style(style::progress(style::DANGER)),
                        text(heard).size(13).color(style::MUTED),
                    ]
                    .spacing(10)
                    .align_y(Center)
                    .into(),
                )
            }
            voice::State::Downloading(p) => Some(
                row![
                    progress_bar(0.0..=1.0, *p)
                        .length(120)
                        .girth(4)
                        .style(style::progress(style::ACCENT)),
                    text(tr!(
                        self.lang,
                        "Téléchargement du modèle vocal… {}",
                        "Downloading the voice model… {}",
                        percent(self.lang, *p)
                    ))
                    .size(13)
                    .color(style::MUTED),
                ]
                .spacing(10)
                .align_y(Center)
                .into(),
            ),
            voice::State::Error(e) => Some(text(e.clone()).size(13).color(style::DANGER).into()),
            _ => None,
        };
        if let Some(status) = status {
            body = body.push(status);
        }

        let card = container(body)
            .padding(12)
            .max_width(640)
            .style(style::floating);
        // La structure ne doit pas changer quand un message apparaît : iced perdrait
        // l'état du champ (et donc le focus) s'il changeait de place dans l'arbre.
        let feedback: Element<'a, Message> = match &game.feedback {
            Some(feedback) => feedback_chip(feedback),
            None => space().into(),
        };
        column![
            container(feedback).height(34).align_y(Vertical::Bottom),
            card
        ]
        .spacing(8)
        .align_x(Center)
        .into()
    }

    fn sidebar<'a>(&'a self, game: &'a Game) -> Element<'a, Message> {
        let quiz = &game.quiz;
        let mut body = Column::new().spacing(18);

        let headline = if quiz.mode() == Mode::Free {
            column![
                text(percent(
                    self.lang,
                    quiz.found() as f32 / quiz.total().max(1) as f32
                ))
                .size(34)
                .font(style::FONT_BOLD),
                text({
                    let words = Words::of(&game.world.info, self.lang);
                    let found = quiz.found();
                    // « 1 département trouvé », « 2 régions trouvées ».
                    let (noun, participle) = if plural(self.lang, found).is_empty() {
                        (words.one(), words.agree("trouvé", "found"))
                    } else {
                        (words.many(), words.agree("trouvés", "found"))
                    };
                    tr!(
                        self.lang,
                        "{} {} {} sur {}",
                        "{} {} {} of {}",
                        found,
                        noun,
                        participle,
                        quiz.total()
                    )
                })
                .size(13)
                .color(style::MUTED),
            ]
        } else {
            column![
                text(percent(self.lang, quiz.score()))
                    .size(34)
                    .font(style::FONT_BOLD),
                text({
                    let (mistakes, left) = (quiz.mistakes() as usize, quiz.total() - quiz.done());
                    let words = Words::of(&game.world.info, self.lang);
                    match self.lang {
                        Lang::Fr => format!(
                            "{} du premier coup · {mistakes} erreur{} · {left} {}{}",
                            quiz.perfect(),
                            plural(self.lang, mistakes),
                            words.agree("restant", ""),
                            plural(self.lang, left),
                        ),
                        Lang::En => format!(
                            "{} first try · {mistakes} mistake{} · {left} left",
                            quiz.perfect(),
                            plural(self.lang, mistakes),
                        ),
                    }
                })
                .size(13)
                .color(style::MUTED),
            ]
        };
        body = body.push(headline.spacing(2));

        // Carte de repère (numéros, drapeaux) : étiquettes au choix, retenues par quiz et mode.
        let choices = game.label_choices();
        if !choices.is_empty() {
            use crate::settings::MapLabels;
            let current = self.map_labels(game);
            let pills = choices.iter().map(|&labels| {
                let name = match labels {
                    MapLabels::None => tr!(self.lang, "Aucune", "None"),
                    MapLabels::Names => tr!(self.lang, "Noms", "Names"),
                    MapLabels::Numbers => tr!(self.lang, "Numéros", "Numbers"),
                };
                button(text(name).size(13))
                    .padding([6, 12])
                    .style(style::pill(labels == current))
                    .on_press(Message::SetLabels(labels))
                    .into()
            });
            body = body.push(
                column![
                    section_title(&tr!(self.lang, "Étiquettes de la carte", "Map labels")),
                    Row::with_children(pills).spacing(4),
                ]
                .spacing(8),
            );
        }

        // Avancement par continent ou par sous-région (mode libre, zones assez grandes).
        if quiz.mode() == Mode::Free {
            // Un regroupement qui couvre tout le quiz (« Par numéro ») n'est pas une zone.
            let whole = game.world.regions[0].members.len();
            let in_quiz = |region: &&geo_core::Region| {
                region.members.len() < whole
                    && region.members.iter().any(|&c| quiz.mark(c).is_some())
            };
            let count_of = |kind: RegionKind| {
                game.world
                    .regions
                    .iter()
                    .filter(|r| r.kind == kind && !r.hidden)
                    .filter(in_quiz)
                    .count()
            };
            let (continents, subs) = (count_of(RegionKind::Continent), count_of(RegionKind::Sub));
            // Le choix n'a de sens que si la partie couvre plusieurs continents et que les deux
            // niveaux diffèrent (pour les régions françaises, il n'y a pas de sous-niveau).
            let choice_useful = continents > 1 && subs > 1;
            let by_continent = continents > 1 && (self.settings.by_continent || subs <= 1);
            let kind = if by_continent {
                RegionKind::Continent
            } else {
                RegionKind::Sub
            };
            let mut rows = Column::new().spacing(12);
            let mut count = 0;
            for region in game
                .world
                .regions
                .iter()
                .filter(|r| r.kind == kind)
                .filter(in_quiz)
            {
                let members: Vec<usize> = region
                    .members
                    .iter()
                    .copied()
                    .filter(|&c| quiz.mark(c).is_some())
                    .collect();
                if members.is_empty() {
                    continue;
                }
                count += 1;
                let found = members
                    .iter()
                    .filter(|&&c| matches!(quiz.mark(c), Some(Mark::Found { .. })))
                    .count();
                let color = if found == members.len() {
                    style::SUCCESS
                } else {
                    style::ACCENT
                };
                rows = rows.push(
                    column![
                        row![
                            text(region.name.get(self.lang)).size(13).width(Fill),
                            text(format!("{found}/{}", members.len()))
                                .size(12)
                                .color(style::MUTED),
                        ],
                        progress_bar(0.0..=members.len() as f32, found as f32)
                            .girth(4)
                            .style(style::progress(color)),
                    ]
                    .spacing(5),
                );
            }
            if count > 1 {
                let mut header = row![
                    section_title(&tr!(self.lang, "Avancement", "Progress")),
                    space::horizontal()
                ]
                .align_y(Center)
                .spacing(4);
                if choice_useful {
                    let levels = &game.world.info.levels;
                    let choice = |label: &str, value: bool| {
                        button(text(label.to_owned()).size(11))
                            .padding([3, 8])
                            .style(style::pill(by_continent == value))
                            .on_press(Message::ByContinent(value))
                    };
                    header = header
                        .push(choice(levels[0].get(self.lang), true))
                        .push(choice(levels[1].get(self.lang), false));
                }
                body = body.push(column![header, rows].spacing(12));
            }
        }

        let mut recent = Column::new().spacing(8);
        for &country in game.history.iter().rev().take(14) {
            let mark = quiz.mark(country);
            let note = match mark {
                Some(Mark::Found { tries: 1 }) => String::new(),
                Some(Mark::Found { tries: 2 }) => tr!(self.lang, "2e essai", "2nd try"),
                Some(Mark::Found { .. }) => tr!(self.lang, "3e essai", "3rd try"),
                Some(Mark::Missed) => tr!(self.lang, "raté", "missed"),
                _ => String::new(),
            };
            recent = recent.push(
                row![
                    container(space())
                        .width(8)
                        .height(8)
                        .style(style::dot(map::mark_color(mark))),
                    text(place_label(game.world, country, self.lang))
                        .size(13)
                        .width(Fill),
                    text(note).size(12).color(style::MUTED),
                ]
                .spacing(10)
                .align_y(Center),
            );
        }
        if !game.history.is_empty() {
            body = body.push(
                column![
                    section_title(&tr!(self.lang, "Dernières réponses", "Recent answers")),
                    recent
                ]
                .spacing(12),
            );
        }

        container(scrollable(body.padding(20)).height(Fill))
            .width(290)
            .height(Fill)
            .style(style::sidebar)
            .into()
    }

    fn summary<'a>(&'a self, game: &'a Game) -> Element<'a, Message> {
        let quiz = &game.quiz;
        let title = if quiz.score() >= 1.0 {
            tr!(self.lang, "Parfait !", "Perfect!")
        } else if game.timed_out {
            tr!(self.lang, "Temps écoulé !", "Time's up!")
        } else {
            tr!(self.lang, "Partie terminée", "Game over")
        };
        let stat = |label: String, value: String| {
            container(
                column![
                    text(value).size(22).font(style::FONT_BOLD),
                    text(label).size(12).color(style::MUTED)
                ]
                .align_x(Horizontal::Center)
                .spacing(2),
            )
            .padding([12, 18])
            .width(Fill)
            .style(|_: &Theme| container::Style {
                background: Some(style::SURFACE_2.into()),
                border: iced::Border {
                    radius: 12.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
        };
        let mut content = column![
            text(title).size(28).font(style::FONT_BOLD),
            text(format!(
                "{} · {}",
                game.title(self.lang),
                mode_title(quiz.mode(), &game.world.info, self.lang)
            ))
            .size(14)
            .color(style::MUTED),
            row![
                stat("score".into(), percent(self.lang, quiz.score())),
                stat(
                    Words::of(&game.world.info, self.lang).agree("trouvés", "found"),
                    format!("{}/{}", quiz.found(), quiz.total())
                ),
                stat(tr!(self.lang, "temps", "time"), clock(game.elapsed())),
            ]
            .spacing(10),
        ]
        .spacing(14)
        .align_x(Center);
        if game.new_record {
            content = content.push(
                container(
                    text(tr!(self.lang, "Nouveau record !", "New best!"))
                        .size(13)
                        .font(style::FONT_SEMIBOLD),
                )
                .padding([5, 12])
                .style(style::chip(style::SUCCESS)),
            );
        }
        if quiz.missed() > 0 {
            content = content.push(
                text({
                    let words = Words::of(&game.world.info, self.lang);
                    match self.lang {
                        Lang::Fr => format!(
                            "Les {} {} sont en rouge sur la carte.",
                            words.many(),
                            words.agree("ratés", "")
                        ),
                        Lang::En => format!("Missed {} are red on the map.", words.many()),
                    }
                })
                .size(13)
                .color(style::MUTED),
            );
        }
        if quiz.recovered() > 0 {
            let n = quiz.recovered();
            content = content.push(
                text(match self.lang {
                    Lang::Fr => format!(
                        "{n} {} en seconde chance.",
                        Words::of(&game.world.info, self.lang)
                            .agree(if n > 1 { "retrouvés" } else { "retrouvé" }, "")
                    ),
                    Lang::En => format!("{n} got right on the second chance."),
                })
                .size(13)
                .color(style::ACCENT),
            );
        }
        // Lieux ratés de cette partie, à réviser aussitôt.
        let missed: Vec<usize> = quiz
            .members()
            .iter()
            .copied()
            .filter(|&c| quiz.mark(c) == Some(Mark::Missed))
            .collect();
        if !missed.is_empty() {
            content = content.push(
                button(
                    row![
                        icon(Icon::Target, 14.0, style::TEXT),
                        text(tr!(
                            self.lang,
                            "Réviser les erreurs ({})",
                            "Review mistakes ({})",
                            missed.len()
                        ))
                        .size(14),
                    ]
                    .spacing(8)
                    .align_y(Center),
                )
                .padding([10, 16])
                .style(style::secondary)
                .on_press(Message::Review(missed)),
            );
        }
        let mut buttons = row![
            button(text(tr!(self.lang, "Voir la carte", "See the map")).size(14))
                .padding([10, 16])
                .style(style::secondary)
                .on_press(Message::CloseSummary),
        ]
        .spacing(10);
        // Numéros et drapeaux : aussi les réponses en liste (numéro · nom, drapeau et pays).
        if game.world.info.numbers || game.world.info.flags {
            buttons = buttons.push(
                button(text(tr!(self.lang, "Réponses", "Answers")).size(14))
                    .padding([10, 16])
                    .style(style::secondary)
                    .on_press(Message::ShowAnswers(true)),
            );
        }
        content = content.push(
            buttons
                .push(
                    button(text(tr!(self.lang, "Menu", "Menu")).size(14))
                        .padding([10, 16])
                        .style(style::secondary)
                        .on_press(Message::BackToMenu),
                )
                .push(
                    button(
                        text(tr!(self.lang, "Rejouer", "Play again"))
                            .size(14)
                            .font(style::FONT_SEMIBOLD),
                    )
                    .padding([10, 20])
                    .style(style::primary)
                    .on_press(Message::Restart),
                ),
        );
        let card = container(content)
            .padding(28)
            .max_width(480)
            .style(style::floating);
        opaque(
            container(card)
                .center(Fill)
                .style(|_: &Theme| container::Style {
                    background: Some(style::with_alpha(Color::BLACK, 0.45).into()),
                    ..Default::default()
                }),
        )
    }
}

impl Game {
    /// Partie sur une zone ; `review` la limite à certains de ses lieux, cadrés de près.
    fn new(
        atlas: usize,
        zone: Zone,
        mode: Mode,
        limit: Option<Duration>,
        lang: Lang,
        review: Option<Vec<usize>>,
    ) -> Self {
        let world = &ATLASES[atlas];
        let members = review.clone().unwrap_or_else(|| zone.members.clone());
        let mut order = members.clone();
        fastrand::shuffle(&mut order);
        let view = match &review {
            Some(places) => map::view_rect(crate::members_view(world, places), zone.center),
            None => map::view_rect(zone.view, zone.center),
        };
        let now = Instant::now();
        Self {
            lang,
            atlas,
            world,
            quiz: Quiz::new(mode, world.countries.len(), members, order),
            projection: Projection::new(world, zone.center),
            zone,
            view,
            camera: Camera::fit(view),
            animation: None,
            manual_camera: false,
            map_size: Size::ZERO,
            hover: None,
            cache: Cache::new(),
            input: String::new(),
            pending: None,
            feedback: None,
            flash: None,
            started: now,
            now,
            ended: None,
            limit,
            timed_out: false,
            summary: false,
            new_record: false,
            history: Vec::new(),
            locator: None,
            review,
            choices: Vec::new(),
            choices_for: None,
            answers_list: false,
            click_first: false,
            picked: None,
        }
        .with_choices()
    }

    fn with_choices(mut self) -> Self {
        self.refresh_choices();
        self
    }

    /// Mode « Pays → drapeau » : le drapeau du pays demandé et d'autres de la zone, mélangés.
    fn refresh_choices(&mut self) {
        if self.quiz.mode() != Mode::Choose || self.choices_for == self.quiz.target() {
            return;
        }
        self.choices_for = self.quiz.target();
        self.choices.clear();
        let Some(target) = self.quiz.target() else {
            return;
        };
        let mut others: Vec<usize> = self
            .quiz
            .members()
            .iter()
            .copied()
            .filter(|&c| c != target)
            .collect();
        fastrand::shuffle(&mut others);
        others.truncate(CHOICES - 1);
        others.push(target);
        fastrand::shuffle(&mut others);
        self.choices = others;
    }

    /// Les clics sur la carte répondent : « Trouver sur la carte », « Drapeau → carte ».
    /// Cliquer d'abord : un lieu à trouver devient le lieu à nommer ; un lieu déjà trouvé
    /// clignote.
    fn pick(&mut self, country: usize) {
        match self.quiz.mark(country) {
            Some(Mark::Pending) => {
                self.picked = Some(country);
                self.pending = None;
                self.input.clear();
            }
            Some(_) => {
                let name = place_label(self.world, country, self.lang);
                self.say(
                    tr!(self.lang, "Déjà trouvé : {}", "Already found: {}", name),
                    style::WARNING,
                );
                self.flash(country, style::WARNING, 900);
            }
            None => {}
        }
    }

    /// Cliquer d'abord : un nom donné pour le lieu choisi. Juste, il est trouvé ; faux, le nom
    /// donné est écarté (sans dire le bon).
    fn answer_picked(&mut self, country: usize) {
        let Some(picked) = self.picked else {
            let words = Words::of(&self.world.info, self.lang);
            self.say(
                tr!(
                    self.lang,
                    "Cliquez d'abord sur {} de la carte",
                    "First click {} on the map",
                    words.a()
                ),
                style::MUTED,
            );
            return;
        };
        if country == picked {
            let outcome = self.quiz.submit(country);
            self.apply(outcome);
            self.picked = None;
        } else {
            self.input.clear();
            let name = place_label(self.world, country, self.lang);
            self.say(
                tr!(
                    self.lang,
                    "✕ Non, ce n'est pas : {}",
                    "✕ No, that's not: {}",
                    name
                ),
                style::DANGER,
            );
        }
    }

    fn map_answers(&self) -> bool {
        self.quiz.mode() == Mode::Locate && !self.world.info.numbers
    }

    /// Le lieu demandé est mis en évidence sur la carte (« Nommer », « Pays → drapeau ») ; dans
    /// les autres modes, la carte n'est qu'un repère et ne trahit pas la réponse.
    fn shows_target(&self) -> bool {
        let info = &self.world.info;
        match self.quiz.mode() {
            Mode::Identify => !info.numbers && !info.flags,
            Mode::Choose => true,
            _ => false,
        }
    }

    /// Réponse tapée ou dite (champ de saisie).
    fn typed(&self) -> bool {
        match self.quiz.mode() {
            Mode::Free | Mode::Identify => true,
            Mode::Locate => self.world.info.numbers,
            Mode::Choose => false,
        }
    }

    /// Étiquettes proposées pour la carte de repère : aucune hors des quiz de numéros et de
    /// drapeaux, où la carte ne donne pas la réponse.
    fn label_choices(&self) -> &'static [crate::settings::MapLabels] {
        use crate::settings::MapLabels::{Names, None, Numbers};
        let info = &self.world.info;
        if info.numbers {
            &[None, Names, Numbers]
        } else if info.flags && self.quiz.mode() != Mode::Locate {
            &[None, Names]
        } else {
            &[]
        }
    }

    /// Étiquettes par défaut : les numéros pour trouver un nom à partir d'un numéro, les noms
    /// pour trouver un numéro ou un drapeau, rien pour reconnaître un drapeau.
    fn default_labels(&self) -> crate::settings::MapLabels {
        use crate::settings::MapLabels;
        match (self.world.info.numbers, self.quiz.mode()) {
            (true, Mode::Identify) => MapLabels::Numbers,
            (true, _) | (false, Mode::Choose) => MapLabels::Names,
            _ => MapLabels::None,
        }
    }

    /// Titre de la partie : la zone, précédée de « Révision » le cas échéant.
    fn title(&self, lang: Lang) -> String {
        let zone = self.zone.name.get(lang);
        match self.review {
            Some(_) => tr!(lang, "Révision · {zone}", "Review · {zone}"),
            None => zone.to_owned(),
        }
    }

    fn elapsed(&self) -> Duration {
        let elapsed = self
            .ended
            .unwrap_or(self.now)
            .saturating_duration_since(self.started);
        self.limit.map_or(elapsed, |limit| elapsed.min(limit))
    }

    /// Temps restant au minuteur, s'il est activé.
    fn remaining(&self) -> Option<Duration> {
        self.limit.map(|limit| limit.saturating_sub(self.elapsed()))
    }

    fn say(&mut self, text: impl Into<String>, color: Color) {
        self.feedback = Some(Feedback {
            text: text.into(),
            color,
            at: self.now,
        });
    }

    fn flash(&mut self, country: usize, color: Color, millis: u64) {
        self.flash = Some((country, color, self.now, Duration::from_millis(millis)));
    }

    fn animate_to(&mut self, to: Camera) {
        if self.map_size == Size::ZERO {
            self.camera = to;
            self.cache.clear();
            return;
        }
        self.animation = Some(Animation {
            from: self.camera,
            to,
            start: Instant::now(),
        });
    }

    /// Mode Nommer : s'assure que le pays à deviner est visible.
    fn follow_target(&mut self) {
        let Some(target) = self.quiz.target().filter(|_| self.shows_target()) else {
            return;
        };
        if self.map_size == Size::ZERO {
            return;
        }
        let core = self.projection.core(target);
        let transform = |camera: Camera| Transform::new(camera, self.view, self.map_size);
        // L'utilisateur a pris la main : on ne bouge que si le pays est caché ou trop petit.
        let current = transform(self.camera);
        if self.manual_camera
            && current.nudge(core, SAFE_AREA) == Vector::ZERO
            && core.width.max(core.height) * current.scale >= self.target_min_px()
        {
            self.manual_camera = false;
            return;
        }
        self.manual_camera = false;
        let mut to = self.context_camera(target);
        // Décale juste assez pour que le pays ne soit pas sous l'invite, la barre de saisie
        // ou les boutons.
        to.center += transform(to).nudge(core, SAFE_AREA);
        if to != self.camera {
            self.animate_to(to);
        }
    }

    fn target_min_px(&self) -> f32 {
        TARGET_MIN_SHARE * self.map_size.width.min(self.map_size.height)
    }

    /// Cadrage qui situe le pays dans son contexte : la vue d'ensemble s'il y est assez grand
    /// (`TARGET_MIN_SHARE`), sinon son continent, où un pays minuscule (île, micro-État) est
    /// repéré par le cercle pulsant.
    fn context_camera(&self, target: usize) -> Camera {
        let overview = Camera::fit(self.view);
        let core = self.projection.core(target);
        let scale = Transform::new(overview, self.view, self.map_size).scale;
        if core.width.max(core.height) * scale >= self.target_min_px() {
            return overview;
        }
        // Zone de contexte : le continent, ou la sous-région (départements : leur région).
        let continent = if self.world.info.zoom_sub {
            Some(self.world.countries[target].sub)
        } else {
            self.world.continent_of(target)
        };
        let Some(continent) = continent else {
            return overview;
        };
        let area = map::view_rect(self.world.regions[continent].view, self.zone.center);
        // Inutile si la partie se joue déjà sur ce continent (ou une zone plus petite).
        if area.width >= self.view.width * 0.9 && area.height >= self.view.height * 0.9 {
            return overview;
        }
        Camera::frame(area, self.view, self.map_size)
    }

    fn after_answer(&mut self) {
        self.cache.clear();
        self.refresh_choices();
        self.follow_target();
    }

    /// Réagit au résultat d'une réponse.
    fn apply(&mut self, outcome: Outcome) {
        let lang = self.lang;
        let name = |c: usize| place_label(self.world, c, lang);
        match outcome {
            Outcome::Found(c) => {
                self.input.clear();
                self.say(format!("✓ {}", name(c)), style::SUCCESS);
                self.flash(c, style::SUCCESS, 900);
                self.history.push(c);
            }
            Outcome::AlreadyFound(c) => {
                self.say(
                    tr!(lang, "Déjà trouvé : {}", "Already found: {}", name(c)),
                    style::WARNING,
                );
                self.flash(c, style::WARNING, 900);
            }
            Outcome::OutOfScope(c) => self.say(
                tr!(
                    lang,
                    "{} ne fait pas partie de la zone",
                    "{} isn't in this area",
                    name(c)
                ),
                style::MUTED,
            ),
            Outcome::Correct { country, tries } => {
                self.input.clear();
                let color = map::mark_color(Some(Mark::Found { tries }));
                self.say(format!("✓ {}", name(country)), color);
                self.flash(country, color, 900);
                self.history.push(country);
            }
            Outcome::Wrong { guess, .. } => {
                self.input.clear();
                self.say(
                    tr!(
                        lang,
                        "✕ Non, ce n'est pas : {}",
                        "✕ No, that's not: {}",
                        name(guess)
                    ),
                    style::DANGER,
                );
                // Le lieu donné à tort, situé sur la carte (le pays du drapeau choisi).
                if matches!(self.quiz.mode(), Mode::Locate | Mode::Choose) {
                    self.flash(guess, style::DANGER, 1200);
                }
            }
            Outcome::Revealed { target, .. } => {
                self.input.clear();
                self.say(
                    tr!(lang, "C'était : {}", "It was: {}", name(target)),
                    style::DANGER,
                );
                self.flash(target, style::DANGER, 2000);
                self.history.push(target);
            }
            Outcome::Recovered(c) => {
                self.input.clear();
                self.say(
                    tr!(lang, "✓ Retrouvé : {}", "✓ Got it this time: {}", name(c)),
                    style::ACCENT,
                );
                self.flash(c, style::ACCENT, 900);
                self.history.push(c);
            }
            Outcome::Ignored => {}
        }
        self.after_answer();
    }
}

/// Mention d'une question posée une seconde fois, après un échec plus tôt dans la partie.
fn second_chance<'a>(lang: Lang) -> Element<'a, Message> {
    text(tr!(lang, "Seconde chance", "Second chance"))
        .size(12)
        .font(style::FONT_SEMIBOLD)
        .color(style::lighten(style::ACCENT, 0.2))
        .into()
}

/// La saisie vocale a-t-elle un sens ? Pas pour taper des numéros.
fn voice_allowed(game: &Game) -> bool {
    !(game.world.info.numbers && game.quiz.mode() == Mode::Locate)
        && game.quiz.mode() != Mode::Choose
}

fn has_digit(answer: &str) -> bool {
    answer.chars().any(|c| c.is_ascii_digit())
}

/// Reconnaissance des noms seuls, sans les numéros (« 75 », « 2A »).
fn name_matcher(world: &World) -> Matcher {
    Matcher::with_filter(world, |answer| !has_digit(answer))
}

/// Le texte saisi est-il aussi le début du nom d'un autre pays encore à trouver ?
fn is_prefix_of_other(world: &World, input: &str, country: usize, quiz: &Quiz) -> bool {
    let typed = geo_core::normalize(input);
    quiz.members().iter().any(|&other| {
        other != country
            && quiz.mark(other) == Some(Mark::Pending)
            && world.countries[other]
                .answers
                .iter()
                .any(|a| a.len() > typed.len() && a.starts_with(&typed))
    })
}

fn feedback_chip<'a>(feedback: &Feedback) -> Element<'a, Message> {
    container(
        text(feedback.text.clone())
            .size(14)
            .font(style::FONT_SEMIBOLD),
    )
    .padding([7, 14])
    .style(style::chip(feedback.color))
    .into()
}

fn section_title<'a>(label: &str) -> Element<'a, Message> {
    text(label.to_uppercase())
        .size(12)
        .font(style::FONT_SEMIBOLD)
        .color(style::MUTED)
        .into()
}

/// Modes proposés par un quiz, dans l'ordre d'apprentissage : reconnaître avant de se
/// rappeler, et l'ordre aléatoire de « Nommer » en dernier (sans carte, seulement les deux sens
/// numéro ↔ nom).
pub fn modes(info: &Info) -> &'static [Mode] {
    if info.flags {
        &[Mode::Choose, Mode::Locate, Mode::Identify]
    } else if info.numbers {
        &[Mode::Locate, Mode::Identify]
    } else {
        &[Mode::Locate, Mode::Free, Mode::Identify]
    }
}

/// Étape du parcours d'un quiz : découvrir la carte, puis chaque mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Discover,
    Play(Mode),
}

/// Part des lieux acquis à partir de laquelle l'étape suivante est conseillée.
const STEP_KNOWN: f32 = 0.8;

/// « Tous les pays », « Nommer la région », « Numéro → nom » ; « All countries »…
pub fn mode_title(mode: Mode, info: &Info, lang: Lang) -> String {
    let w = Words::of(info, lang);
    if info.flags {
        return match mode {
            Mode::Locate => tr!(lang, "Drapeau → carte", "Flag → map"),
            Mode::Choose => tr!(lang, "Pays → drapeau", "Country → flag"),
            _ => tr!(lang, "Drapeau → pays", "Flag → country"),
        };
    }
    match (info.numbers, mode) {
        (true, Mode::Locate) => tr!(lang, "Nom → numéro", "Name → number"),
        (true, _) => tr!(lang, "Numéro → nom", "Number → name"),
        (false, Mode::Free) => capitalize(&w.all()),
        (false, Mode::Identify) => tr!(lang, "Nommer {}", "Name {}", w.the()),
        (false, Mode::Locate) => tr!(lang, "Trouver sur la carte", "Find on the map"),
        (false, Mode::Choose) => tr!(lang, "Choisir", "Choose"),
    }
}

fn mode_description(mode: Mode, info: &Info, lang: Lang) -> String {
    let w = Words::of(info, lang);
    if info.flags {
        return match mode {
            Mode::Locate => tr!(
                lang,
                "Un drapeau s'affiche : cliquer sur son pays sur la carte.",
                "A flag appears: click its country on the map."
            ),
            Mode::Choose => tr!(
                lang,
                "Un pays s'allume sur la carte : choisir son drapeau parmi six.",
                "A country lights up on the map: pick its flag among six."
            ),
            _ => tr!(
                lang,
                "Un drapeau s'affiche : donner le nom du pays. Au clavier ou à la voix.",
                "A flag appears: name the country. By keyboard or voice."
            ),
        };
    }
    match (info.numbers, mode) {
        (true, Mode::Locate) => tr!(
            lang,
            "Le nom {} s'affiche : taper son numéro.",
            "The name {} appears: type its number.",
            w.of_a()
        ),
        (true, _) => tr!(
            lang,
            "Un numéro s'affiche : donner le nom {}. Au clavier ou à la voix.",
            "A number appears: give the name {}. By keyboard or voice.",
            w.of_the()
        ),
        (false, Mode::Free) => tr!(
            lang,
            "Citer {} de la zone, dans n'importe quel ordre. Au clavier ou à la voix.",
            "Name {} in the area, in any order. By keyboard or voice.",
            w.all()
        ),
        (false, Mode::Identify) => tr!(
            lang,
            "{} s'allume sur la carte : donner son nom.",
            "{} lights up on the map: give its name.",
            capitalize(&w.a())
        ),
        (false, Mode::Locate) => tr!(
            lang,
            "Un nom s'affiche : cliquer dessus sur la carte.",
            "A name appears: click it on the map."
        ),
        (false, Mode::Choose) => tr!(
            lang,
            "Choisir la bonne réponse parmi plusieurs.",
            "Pick the right answer among several."
        ),
    }
}

/// Nom d'un lieu tel qu'affiché en partie : précédé de son numéro dans un quiz sans carte
/// (« 75 · Paris »).
fn place_label(world: &World, country: usize, lang: Lang) -> String {
    let c = &world.countries[country];
    match world.info.numbers.then(|| crate::number_of(c)).flatten() {
        Some(number) => format!("{number} · {}", c.name.get(lang)),
        None => c.name.get(lang).to_owned(),
    }
}

fn score_color(score: f32) -> Color {
    match score {
        s if s >= 0.9 => style::SUCCESS,
        s if s >= 0.6 => style::WARNING,
        s if s >= 0.3 => style::ORANGE,
        _ => style::DANGER,
    }
}

/// « 88 % » en français, « 88% » en anglais.
fn percent(lang: Lang, value: f32) -> String {
    let n = (value * 100.0).round() as i32;
    tr!(lang, "{n} %", "{n}%")
}

/// Marque du pluriel : « 2 parties », « 0 partie » ; « 0 games », « 1 game ».
fn plural(lang: Lang, n: usize) -> &'static str {
    let many = match lang {
        Lang::Fr => n > 1,
        Lang::En => n != 1,
    };
    if many { "s" } else { "" }
}

fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_not_names() {
        let departements = ATLASES
            .iter()
            .position(|a| a.info.id == "fr-departements")
            .unwrap();
        let matcher = name_matcher(&ATLASES[departements]);
        assert!(matcher.lookup("30").is_none());
        assert!(matcher.lookup("2A").is_none());
        assert!(matcher.lookup("971").is_none());
        let gard = matcher.lookup("Gard").unwrap();
        assert_eq!(ATLASES[departements].countries[gard].code, "FR-30");
    }

    /// Au clavier, une mauvaise réponse est validée d'elle-même, comme une bonne : attendre
    /// Entrée la trahirait. Un nom qui peut s'allonger (« Niger ») attend une pause.
    #[test]
    fn typed_wrong_answers_are_submitted_too() {
        let (mut app, _) = App::new();
        let game = Game::new(
            0,
            ATLASES[0].zone(&[0]),
            Mode::Identify,
            None,
            Lang::Fr,
            None,
        );
        let target = game.quiz.target().unwrap();
        let matcher = &app.matchers[0];
        let pick = |extendable: bool| {
            *game
                .quiz
                .members()
                .iter()
                .find(|&&c| {
                    let name = game.world.countries[c].name.get(Lang::Fr);
                    c != target
                        && matcher.lookup(name) == Some(c)
                        && matcher.can_extend(c) == extendable
                })
                .unwrap()
        };
        let (plain, extendable) = (pick(false), pick(true));
        let name = |c: usize| game.world.countries[c].name.get(Lang::Fr).to_owned();
        let (plain, extendable) = (name(plain), name(extendable));
        app.game = Some(game);

        app.on_input(plain);
        let game = app.game.as_ref().unwrap();
        assert_eq!(game.quiz.wrong_tries(), 1);
        assert!(game.input.is_empty());

        app.on_input(extendable);
        let game = app.game.as_ref().unwrap();
        assert_eq!(game.quiz.wrong_tries(), 1);
        assert!(game.pending.is_some());
        let later = game.now + AMBIGUOUS_DELAY + Duration::from_millis(50);
        app.on_tick(later);
        let game = app.game.as_ref().unwrap();
        assert_eq!(game.quiz.wrong_tries(), 2);
        assert!(game.input.is_empty());
    }

    /// Tout citer en cliquant d'abord : un nom ne compte que pour le lieu choisi ; juste, il est
    /// trouvé et le choix se libère ; faux ou sans choix, rien n'est trouvé.
    #[test]
    fn click_first_names_the_picked_place() {
        let (mut app, _) = App::new();
        let mut game = Game::new(0, ATLASES[0].zone(&[0]), Mode::Free, None, Lang::Fr, None);
        game.click_first = true;
        app.game = Some(game);
        let code = |c: &str| {
            ATLASES[0]
                .countries
                .iter()
                .position(|x| x.code == c)
                .unwrap()
        };
        let (france, spain) = (code("FRA"), code("ESP"));

        app.on_input("Espagne".into());
        let game = app.game.as_mut().unwrap();
        assert_eq!(
            game.quiz.mark(spain),
            Some(Mark::Pending),
            "sans choix, rien"
        );

        game.pick(france);
        game.input.clear();
        app.on_input("Espagne".into());
        let game = app.game.as_mut().unwrap();
        assert_eq!(game.quiz.mark(spain), Some(Mark::Pending), "mauvais nom");
        assert_eq!(game.picked, Some(france));
        assert!(game.input.is_empty());

        app.on_input("France".into());
        let game = app.game.as_ref().unwrap();
        assert!(matches!(game.quiz.mark(france), Some(Mark::Found { .. })));
        assert_eq!(game.picked, None);
    }

    /// L'étape conseillée suit la plus avancée acquise : « Tous les pays » acquis conseille
    /// « Nommer », sans repasser par « Trouver ».
    #[test]
    fn recommended_step_follows_the_furthest_acquired() {
        let (mut app, _) = App::new();
        app.progress = Progress::default();
        app.atlas = 0;
        app.zone = ATLASES[0].zone_by_id("europe").unwrap();
        assert_eq!(app.recommended_step(), Step::Discover);

        let zone = app.zone.clone();
        let codes: Vec<String> = zone
            .members
            .iter()
            .map(|&c| ATLASES[0].countries[c].code.clone())
            .collect();
        let game = |mode: Mode| Session {
            when: progress::now(),
            atlas: "monde".into(),
            mode,
            region: "europe".into(),
            total: codes.len() as u32,
            found: codes.len() as u32,
            perfect: codes.len() as u32,
            score: 1.0,
            seconds: 300,
            missed: vec![],
            limit: None,
            review: false,
            answers: codes
                .iter()
                .map(|code| progress::Attempt {
                    code: code.clone(),
                    tries: Some(1),
                    ms: 1000,
                    wrong: vec![],
                })
                .collect(),
        };
        // Une partie parfaite : pas encore acquis (il en faut deux), on commence par « Trouver ».
        app.progress.sessions.push(game(Mode::Free));
        assert_eq!(app.recommended_step(), Step::Play(Mode::Locate));
        // Deux parties parfaites de « Tous les pays » : acquis, « Nommer » est conseillé.
        app.progress.sessions.push(game(Mode::Free));
        assert_eq!(app.recommended_step(), Step::Play(Mode::Identify));
    }

    /// Ctrl+clic sur trois régions : la partie porte sur l'union de leurs départements et
    /// s'enregistre dans la série de la combinaison, sans toucher à celle d'une région seule.
    #[test]
    fn combined_regions_make_their_own_series() {
        let (mut app, _) = App::new();
        app.progress = Progress::default();
        let atlas = ATLASES
            .iter()
            .position(|a| a.info.id == "fr-departements")
            .unwrap();
        let _ = app.update(Message::OpenQuiz(atlas));
        let world = app.world();
        let region = |id: &str| world.region(id).unwrap();
        let _ = app.update(Message::SelectRegion(region("occ")));
        let _ = app.update(Message::Key(keyboard::Event::ModifiersChanged(
            keyboard::Modifiers::CTRL,
        )));
        let _ = app.update(Message::SelectRegion(region("pac")));
        let _ = app.update(Message::SelectRegion(region("naq")));
        let _ = app.update(Message::Key(keyboard::Event::ModifiersChanged(
            keyboard::Modifiers::empty(),
        )));
        assert_eq!(app.zone.id, "naq+occ+pac");
        let count = ["occ", "pac", "naq"]
            .iter()
            .map(|id| world.regions[region(id)].members.len())
            .sum::<usize>();
        assert_eq!(app.zone.members.len(), count);
        assert_eq!(app.preview.zone.id, app.zone.id, "aperçu à jour");
        // Sans Ctrl ni « Combiner », un clic revient à une seule région.
        let _ = app.update(Message::SelectRegion(region("bre")));
        assert_eq!(app.zone.id, "bre");
        // « Combiner » : les clics cochent ; le dernier clic ne vide jamais la sélection.
        let _ = app.update(Message::Combine(true));
        let _ = app.update(Message::SelectRegion(region("occ")));
        let _ = app.update(Message::SelectRegion(region("bre")));
        let _ = app.update(Message::SelectRegion(region("occ")));
        assert_eq!(app.zone.id, "occ");

        let _ = app.update(Message::SelectRegion(region("naq")));
        let _ = app.update(Message::SelectRegion(region("pac")));
        let _ = app.update(Message::SelectMode(Mode::Free));
        let _ = app.update(Message::Start);
        let game = app.game.as_mut().unwrap();
        assert_eq!(game.quiz.total(), count);
        for c in game.zone.members.clone() {
            let outcome = game.quiz.submit(c);
            game.apply(outcome);
        }
        app.check_finished();
        let session = app.progress.sessions.last().unwrap();
        assert_eq!(session.region, "naq+occ+pac");
        assert_eq!(
            app.progress
                .runs("fr-departements", Mode::Free, "naq+occ+pac")
                .len(),
            1
        );
        assert!(
            app.progress
                .runs("fr-departements", Mode::Free, "occ")
                .is_empty()
        );
        // L'étape conseillée se calcule sur les lieux de la combinaison.
        assert_ne!(app.recommended_step(), Step::Discover);
    }

    /// Application prête à écouter, sur le monde entier en « Tout citer », avec des réglages
    /// non enregistrés ; le récepteur reçoit les commandes envoyées au micro.
    fn voice_app() -> (App, iced::futures::channel::mpsc::Receiver<voice::Command>) {
        let (mut app, _) = App::new();
        app.settings = Settings::default();
        let (tx, rx) = iced::futures::channel::mpsc::channel(16);
        app.voice.commands = Some(tx);
        app.voice.installed = true;
        app.voice.state = voice::State::Idle;
        app.atlas = 0;
        app.zone = ATLASES[0].zone(&[0]);
        app.mode = Mode::Free;
        (app, rx)
    }

    /// Commandes envoyées au micro depuis le dernier appel.
    fn sent(rx: &mut iced::futures::channel::mpsc::Receiver<voice::Command>) -> Vec<String> {
        let mut commands = Vec::new();
        while let Ok(command) = rx.try_recv() {
            commands.push(format!("{command:?}"));
        }
        commands
    }

    /// Une partie finie micro allumé : la suivante le rallume.
    #[test]
    fn mic_comes_back_on_next_game() {
        let (mut app, mut rx) = voice_app();
        let _ = app.update(Message::Start);
        assert!(sent(&mut rx).is_empty(), "micro jamais allumé");

        app.toggle_mic();
        assert!(sent(&mut rx)[0].starts_with("Start"));
        assert!(app.settings.mic);
        app.voice.state = voice::State::Listening;

        // La fin de partie coupe le micro sans changer le choix.
        let _ = app.update(Message::BackToMenu);
        assert_eq!(sent(&mut rx), ["Stop"]);
        app.on_voice(voice::Event::State(voice::State::Idle));
        assert!(app.settings.mic);

        let _ = app.update(Message::Start);
        let commands = sent(&mut rx);
        assert_eq!(commands.len(), 1);
        assert!(commands[0].starts_with("Start"));
    }

    /// Coupé à la main, le micro reste coupé aux parties suivantes.
    #[test]
    fn mic_turned_off_stays_off() {
        let (mut app, mut rx) = voice_app();
        app.settings.mic = true;
        let _ = app.update(Message::Start);
        assert!(sent(&mut rx)[0].starts_with("Start"));
        app.voice.state = voice::State::Listening;

        app.toggle_mic();
        assert_eq!(sent(&mut rx), ["Stop"]);
        assert!(!app.settings.mic);
        app.on_voice(voice::Event::State(voice::State::Idle));

        let _ = app.update(Message::BackToMenu);
        let _ = app.update(Message::Start);
        assert!(!sent(&mut rx).iter().any(|c| c.starts_with("Start")));
    }

    /// Un mode sans voix n'allume pas le micro et garde le choix pour la suite.
    #[test]
    fn mic_skips_games_without_voice() {
        let (mut app, mut rx) = voice_app();
        app.settings.mic = true;
        app.mode = Mode::Choose;
        let _ = app.update(Message::Start);
        assert!(sent(&mut rx).is_empty());
        assert!(app.settings.mic);
    }

    /// Sans modèle installé, le début d'une partie ne lance pas de téléchargement.
    #[test]
    fn mic_never_downloads_on_start() {
        let (mut app, mut rx) = voice_app();
        app.settings.mic = true;
        app.voice.installed = false;
        let _ = app.update(Message::Start);
        assert!(sent(&mut rx).is_empty());
    }

    /// Une erreur du micro fait oublier le choix : pas la même erreur à chaque partie.
    #[test]
    fn mic_error_forgets_choice() {
        let (mut app, _rx) = voice_app();
        app.settings.mic = true;
        app.on_voice(voice::Event::State(voice::State::Error(
            "Aucun micro".into(),
        )));
        assert!(!app.settings.mic);
    }

    /// Partie relancée avant la fin de l'arrêt du micro : il se rallume une fois l'ancienne
    /// écoute terminée.
    #[test]
    fn mic_waits_for_previous_session() {
        let (mut app, mut rx) = voice_app();
        app.settings.mic = true;
        let _ = app.update(Message::Start);
        assert!(sent(&mut rx)[0].starts_with("Start"));
        app.voice.state = voice::State::Loading;

        let _ = app.update(Message::BackToMenu);
        let _ = app.update(Message::Start);
        assert_eq!(sent(&mut rx), ["Stop"], "l'ancienne écoute n'est pas finie");

        app.on_voice(voice::Event::State(voice::State::Idle));
        let commands = sent(&mut rx);
        assert_eq!(commands.len(), 1);
        assert!(commands[0].starts_with("Start"));
    }

    /// Coupé à la main pendant l'arrêt : pas de reprise à la fin de l'ancienne écoute.
    #[test]
    fn mic_turned_off_cancels_resume() {
        let (mut app, mut rx) = voice_app();
        app.settings.mic = true;
        let _ = app.update(Message::Start);
        app.voice.state = voice::State::Listening;
        let _ = app.update(Message::BackToMenu);
        let _ = app.update(Message::Start);
        app.toggle_mic();
        let _ = sent(&mut rx);
        app.on_voice(voice::Event::State(voice::State::Idle));
        assert!(sent(&mut rx).is_empty());
        assert!(!app.settings.mic);
    }

    /// Un téléchargement impossible n'est pas une erreur du micro : le choix reste.
    #[test]
    fn download_error_keeps_choice() {
        let (mut app, _rx) = voice_app();
        app.settings.mic = true;
        app.voice.state = voice::State::Downloading(0.5);
        app.on_voice(voice::Event::State(voice::State::Error("Réseau".into())));
        assert!(app.settings.mic);
    }

    /// Localiser se joue en cliquant sur la carte : le micro ne s'y rallume pas.
    #[test]
    fn mic_stays_off_in_locate() {
        let (mut app, mut rx) = voice_app();
        app.settings.mic = true;
        app.mode = Mode::Locate;
        let _ = app.update(Message::Start);
        assert!(sent(&mut rx).is_empty());
        assert!(app.settings.mic);
    }

    /// Durée de construction de l'aperçu (refait à chaque changement de zone).
    #[test]
    #[ignore]
    fn preview_build_time() {
        for region in ["monde", "europe", "oceanie"] {
            let start = Instant::now();
            let _ = Preview::new(0, ATLASES[0].zone_by_id(region).unwrap());
            println!("{region} : {:?}", start.elapsed());
        }
        // Miniatures de l'accueil, construites au démarrage.
        let _ = &*ATLASES;
        let start = Instant::now();
        let _: Vec<Preview> = (0..ATLASES.len())
            .map(|i| Preview::new(i, ATLASES[i].zone(&[0])))
            .collect();
        println!("miniatures : {:?}", start.elapsed());
    }
}
