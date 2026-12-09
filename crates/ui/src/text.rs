//! The words the window says.
//!
//! There is a table for each language, and the window draws the table of
//! the language it is in. The ids of the commands in the words of the
//! toolbar are not translated: an id is the same in every language, and a
//! translated id would be an id nobody could call.

use super::language::Language;
use alita_compose::ShadingMode;
use alita_theme::{Appearance, Theme};

/// Put the words into a sentence.
///
/// The sentence says where the words go with `{0}`, `{1}` and so on, and
/// the words are put in their places. The places are numbered rather than
/// in the order they are filled, so that a language may put a word before
/// the number it belongs to.
pub fn fill(sentence: &str, words: &[&str]) -> String {
    let mut filled = sentence.to_string();
    for (place, word) in words.iter().enumerate() {
        filled = filled.replace(&format!("{{{place}}}"), word);
    }
    // A word that is missing from the sentence would show in the window
    // as a number in braces, so it is caught here instead.
    debug_assert!(!filled.contains('{'), "the sentence is missing a word");
    filled
}

/// Every word the window says.
///
/// The words are held in one table, so that a word that is missing in one
/// language cannot be missing in the other without the compiler saying so.
#[derive(Clone, Copy, Debug)]
pub struct Text {
    /// The name of the section that holds the tree of objects.
    pub section_scene: &'static str,
    /// The name of the section that holds what is selected.
    pub section_selection: &'static str,
    /// The name of the section that holds the view of the scene.
    pub section_view: &'static str,
    /// The name of the section that holds what is being edited.
    pub section_editing: &'static str,
    /// The name of the section that holds the overlays.
    pub section_overlays: &'static str,

    /// What the selection says when there is nothing selected.
    pub nothing_selected: &'static str,
    /// The name of the place of an object.
    pub position: &'static str,
    /// The name of the turn of an object.
    pub rotation: &'static str,
    /// The name of the size of an object.
    pub scale: &'static str,
    /// The name of the colour of an object.
    pub colour: &'static str,
    /// The name of the picture of a material.
    pub picture: &'static str,
    /// The name of the picture that holds the roughness.
    pub roughness_picture: &'static str,
    /// The name of the picture that holds the normals.
    pub normal_picture: &'static str,

    /// The name of the camera.
    pub camera: &'static str,
    /// The name of the viewport.
    pub viewport: &'static str,
    /// The name of the renderer.
    pub renderer: &'static str,
    /// What the renderer says when it is at work.
    pub ready: &'static str,
    /// What the renderer says when it is still waking up.
    pub starting: &'static str,
    /// The name of the way the scene is shaded.
    pub shading: &'static str,
    /// The name of the way the scene is shaded in wires.
    pub shading_wireframe: &'static str,
    /// The name of the way the scene is shaded in solid colours.
    pub shading_solid: &'static str,
    /// The name of the way the scene is shaded with its materials.
    pub shading_material: &'static str,

    /// The name of the mode the app is in.
    pub mode: &'static str,
    /// The name of the mode where whole objects are worked on.
    pub mode_object: &'static str,
    /// The name of the mode where the elements of an object are worked on.
    pub mode_edit: &'static str,
    /// What the edited object says when it is gone.
    pub gone: &'static str,
    /// The name of the object being edited.
    pub object: &'static str,
    /// The name of what is selected of the object being edited.
    pub selected: &'static str,
    /// The numbers of what is selected, with their names.
    pub selected_counts: &'static str,

    /// The name of the grid over the floor.
    pub overlay_grid: &'static str,
    /// The name of the axes of the world.
    pub overlay_axes: &'static str,
    /// The name of the mark at the origin.
    pub overlay_cursor: &'static str,
    /// The name of the outline around what is selected.
    pub overlay_selection: &'static str,
    /// The name of the outline of the mesh being edited.
    pub overlay_edit: &'static str,
    /// What a switched on overlay says.
    pub on: &'static str,
    /// What a switched off overlay says.
    pub off: &'static str,

    /// What a material without a picture says.
    pub picture_none: &'static str,
    /// What a picture that is not in memory says.
    pub picture_not_decoded: &'static str,
    /// What a picture that is in memory says.
    pub picture_size: &'static str,

    /// What the tree says when there is nothing in the scene.
    pub scene_empty: &'static str,

    /// What the viewport says while the renderer is waking up.
    pub starting_renderer: &'static str,

    /// What the open button says when the pointer is over it.
    pub open_model: &'static str,
    /// What the save button says when the pointer is over it.
    pub save_model: &'static str,
    /// What the save as button says when the pointer is over it.
    pub save_model_as: &'static str,
    /// What the framing button says when the pointer is over it.
    pub frame_model: &'static str,
    /// What the settings button says when the pointer is over it.
    pub settings: &'static str,
    /// The name of the dialog that opens a model.
    pub dialog_open: &'static str,
    /// The name of the dialog that saves a model.
    pub dialog_save: &'static str,
    /// The name of the kind of file a model is.
    pub filter_model: &'static str,

    /// The name of the appearance setting.
    pub theme: &'static str,
    /// The name of the language setting.
    pub language: &'static str,
    /// The name of the appearance of the machine.
    pub appearance_system: &'static str,
    /// The name of the light appearance.
    pub appearance_light: &'static str,
    /// The name of the dark appearance.
    pub appearance_dark: &'static str,
    /// The name of the language of the machine.
    pub language_system: &'static str,
    /// The name of English.
    pub language_english: &'static str,
    /// The name of Chinese.
    pub language_chinese: &'static str,

    /// What the status bar says when there is no file open.
    pub no_file: &'static str,
    /// The numbers of the scene, with their names.
    pub summary: &'static str,

    /// The name of the dark palette.
    pub palette_studio_dark: &'static str,
    /// The name of the light palette.
    pub palette_studio_light: &'static str,
    /// The name of the midnight palette.
    pub palette_midnight: &'static str,
}

impl Text {
    /// The words of a language.
    ///
    /// The table is a static one, so it can be held without copying it.
    ///
    /// The system is not a language of its own: it stands for the
    /// language of the machine, which is asked of the machine here.
    pub fn for_language(language: Language) -> &'static Text {
        match language {
            Language::Chinese => &CHINESE,
            Language::English => &ENGLISH,
            Language::System => Self::for_language(Language::system()),
        }
    }

    /// The name of an appearance.
    pub fn appearance(self, appearance: Appearance) -> &'static str {
        match appearance {
            Appearance::System => self.appearance_system,
            Appearance::Light => self.appearance_light,
            Appearance::Dark => self.appearance_dark,
        }
    }

    /// The name of a language.
    ///
    /// A language is named in itself, so that it can be picked out of a
    /// list whatever the list is written in.
    pub fn language(self, language: Language) -> &'static str {
        match language {
            Language::System => self.language_system,
            Language::English => self.language_english,
            Language::Chinese => self.language_chinese,
        }
    }

    /// The name of a palette.
    pub fn palette(self, theme: Theme) -> &'static str {
        match theme {
            Theme::StudioDark => self.palette_studio_dark,
            Theme::StudioLight => self.palette_studio_light,
            Theme::Midnight => self.palette_midnight,
        }
    }

    /// The name of a way of shading the scene.
    pub fn shading(self, mode: ShadingMode) -> &'static str {
        match mode {
            ShadingMode::Wireframe => self.shading_wireframe,
            ShadingMode::Solid => self.shading_solid,
            ShadingMode::Material => self.shading_material,
        }
    }
}

/// The words of the window in English.
const ENGLISH: Text = Text {
    section_scene: "Scene",
    section_selection: "Selection",
    section_view: "View",
    section_editing: "Editing",
    section_overlays: "Overlays",

    nothing_selected: "Nothing is selected.",
    position: "Position",
    rotation: "Rotation",
    scale: "Scale",
    colour: "Colour",
    picture: "Picture",
    roughness_picture: "Roughness picture",
    normal_picture: "Normal picture",

    camera: "Camera",
    viewport: "Viewport",
    renderer: "Renderer",
    ready: "ready",
    starting: "starting",
    shading: "Shading",
    shading_wireframe: "Wireframe",
    shading_solid: "Solid",
    shading_material: "Material",

    mode: "Mode",
    mode_object: "object",
    mode_edit: "edit",
    gone: "gone",
    object: "Object",
    selected: "Selected",
    selected_counts: "{0} vertices, {1} edges, {2} faces",

    overlay_grid: "grid",
    overlay_axes: "axes",
    overlay_cursor: "cursor",
    overlay_selection: "selection",
    overlay_edit: "edit",
    on: "on",
    off: "off",

    picture_none: "none",
    picture_not_decoded: "{0} (not decoded)",
    picture_size: "{0} ({1} x {2})",

    scene_empty: "The scene is empty.",

    starting_renderer: "Starting the renderer…",

    open_model: "Open a model file  ·  file.open",
    save_model: "Save the model  ·  file.save",
    save_model_as: "Save the model under another name  ·  file.save",
    frame_model: "Put the whole model in the view  ·  viewport.frame",
    settings: "Settings",
    dialog_open: "Open model",
    dialog_save: "Save model",
    filter_model: "Model",

    theme: "Theme",
    language: "Language",
    appearance_system: "System",
    appearance_light: "Light",
    appearance_dark: "Dark",
    language_system: "System",
    language_english: "English",
    language_chinese: "中文",

    no_file: "no file",
    summary: "{0} objects · {1} selected · undo {2} · {3}",

    palette_studio_dark: "Studio Dark",
    palette_studio_light: "Studio Light",
    palette_midnight: "Midnight",
};

/// The words of the window in Chinese.
const CHINESE: Text = Text {
    section_scene: "场景",
    section_selection: "选择",
    section_view: "视图",
    section_editing: "编辑",
    section_overlays: "叠加层",

    nothing_selected: "未选择对象。",
    position: "位置",
    rotation: "旋转",
    scale: "缩放",
    colour: "颜色",
    picture: "贴图",
    roughness_picture: "粗糙度贴图",
    normal_picture: "法线贴图",

    camera: "相机",
    viewport: "视口",
    renderer: "渲染器",
    ready: "就绪",
    starting: "启动中",
    shading: "着色",
    shading_wireframe: "线框",
    shading_solid: "实体",
    shading_material: "材质",

    mode: "模式",
    mode_object: "物体",
    mode_edit: "编辑",
    gone: "已删除",
    object: "对象",
    selected: "已选择",
    selected_counts: "{0} 顶点, {1} 边, {2} 面",

    overlay_grid: "网格",
    overlay_axes: "坐标轴",
    overlay_cursor: "游标",
    overlay_selection: "选中框",
    overlay_edit: "编辑框",
    on: "开",
    off: "关",

    picture_none: "无",
    picture_not_decoded: "{0}（未解码）",
    picture_size: "{0}（{1} × {2}）",

    scene_empty: "场景是空的。",

    starting_renderer: "正在启动渲染器…",

    open_model: "打开模型文件  ·  file.open",
    save_model: "保存模型  ·  file.save",
    save_model_as: "另存模型  ·  file.save",
    frame_model: "将整个模型放入视野  ·  viewport.frame",
    settings: "设置",
    dialog_open: "打开模型",
    dialog_save: "保存模型",
    filter_model: "模型",

    theme: "主题",
    language: "语言",
    appearance_system: "系统",
    appearance_light: "浅色",
    appearance_dark: "深色",
    language_system: "系统",
    language_english: "English",
    language_chinese: "中文",

    no_file: "未打开文件",
    summary: "{0} 个对象 · 已选 {1} · 撤销 {2} · {3}",

    palette_studio_dark: "影棚深色",
    palette_studio_light: "影棚浅色",
    palette_midnight: "午夜",
};
