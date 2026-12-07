use ratatui::style::Color;
use std::{io::Write, path::Path};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Theme {
    #[default]
    Midnight,
    Catppuccin,
    Nord,
    Dracula,
    Paper,
    Custom(usize),
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub panel: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub warning: Color,
    pub selection: Color,
}

impl Theme {
    pub fn name(self, custom: &[NamedTheme]) -> &str {
        match self {
            Self::Midnight => "Midnight",
            Self::Catppuccin => "Catppuccin",
            Self::Nord => "Nord",
            Self::Dracula => "Dracula",
            Self::Paper => "Paper",
            Self::Custom(index) => custom
                .get(index)
                .map_or("Midnight", |theme| theme.name.as_str()),
        }
    }

    pub fn next(self, custom_count: usize) -> Self {
        match self {
            Self::Midnight => Self::Catppuccin,
            Self::Catppuccin => Self::Nord,
            Self::Nord => Self::Dracula,
            Self::Dracula => Self::Paper,
            Self::Paper if custom_count > 0 => Self::Custom(0),
            Self::Custom(index) if index + 1 < custom_count => Self::Custom(index + 1),
            Self::Paper | Self::Custom(_) => Self::Midnight,
        }
    }

    pub fn load(path: &Path, custom: &[NamedTheme]) -> Self {
        Self::from_name(
            std::fs::read_to_string(path).unwrap_or_default().trim(),
            custom,
        )
    }

    pub fn from_name(name: &str, custom: &[NamedTheme]) -> Self {
        match name {
            "Catppuccin" => Self::Catppuccin,
            "Nord" => Self::Nord,
            "Dracula" => Self::Dracula,
            "Paper" => Self::Paper,
            name => custom
                .iter()
                .position(|theme| theme.name == name)
                .map_or(Self::Midnight, Self::Custom),
        }
    }

    pub fn save(self, path: &Path, custom: &[NamedTheme]) -> anyhow::Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        writeln!(file, "{}", self.name(custom))?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn palette(self) -> Palette {
        let colors = match self {
            Self::Midnight | Self::Custom(_) => [
                0x0f131d, 0x161c29, 0x313d50, 0xe0e8f4, 0x8b9bb2, 0x64dcc3, 0xf5c06e, 0x234245,
            ],
            Self::Catppuccin => [
                0x1e1e2e, 0x242436, 0x45475a, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0xf9e2af, 0x45405c,
            ],
            Self::Nord => [
                0x2e3440, 0x343c4b, 0x4c566a, 0xeceff4, 0xb0bbcc, 0x88c0d0, 0xebcb8b, 0x434f63,
            ],
            Self::Dracula => [
                0x282a36, 0x303240, 0x55576e, 0xf8f8f2, 0xadb0cf, 0xbd93f9, 0xffb86c, 0x48405e,
            ],
            Self::Paper => [
                0xf4f1eb, 0xfffcf6, 0xc5beb1, 0x282d35, 0x626875, 0x006b60, 0x955009, 0xd5e8df,
            ],
        };
        let [bg, panel, border, text, muted, accent, warning, selection] =
            colors.map(|hex| Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8));
        Palette {
            bg,
            panel,
            border,
            text,
            muted,
            accent,
            warning,
            selection,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CustomTheme {
    bg: String,
    panel: String,
    border: String,
    text: String,
    muted: String,
    accent: String,
    warning: String,
    selection: String,
}

pub struct NamedTheme {
    pub name: String,
    pub palette: Palette,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedDefinition {
    name: String,
    colors: CustomTheme,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Collection {
    themes: Vec<NamedDefinition>,
}

pub fn load_custom(path: &Path) -> anyhow::Result<Vec<NamedTheme>> {
    use anyhow::Context;
    use std::io::Read;
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).context("Cannot read custom-theme.json"),
    };
    let mut bytes = Vec::new();
    file.take(65537).read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() <= 65536,
        "custom-theme.json must be at most 64 KiB"
    );
    parse_custom(&bytes)
}

fn parse_custom(bytes: &[u8]) -> anyhow::Result<Vec<NamedTheme>> {
    use anyhow::Context;
    let value: serde_json::Value =
        serde_json::from_slice(bytes).context("Invalid custom-theme.json")?;
    let definitions = if value.get("themes").is_some() {
        serde_json::from_value::<Collection>(value)
            .context("Invalid theme collection")?
            .themes
    } else {
        vec![NamedDefinition {
            name: "Custom".into(),
            colors: serde_json::from_value(value).context("Invalid single-palette theme")?,
        }]
    };
    anyhow::ensure!(
        !definitions.is_empty() && definitions.len() <= 32,
        "Provide between 1 and 32 custom themes"
    );
    let mut names = std::collections::HashSet::new();
    let mut themes = Vec::new();
    for definition in definitions {
        let name = definition.name;
        anyhow::ensure!(
            !name.trim().is_empty()
                && name == name.trim()
                && name.chars().count() <= 24
                && !name.chars().any(char::is_control),
            "Theme names must be 1–24 characters, without control characters or surrounding whitespace"
        );
        let normalized = name.to_lowercase();
        anyhow::ensure!(
            !["midnight", "catppuccin", "nord", "dracula", "paper"].contains(&normalized.as_str()),
            "Custom theme name '{name}' is reserved for a built-in theme"
        );
        anyhow::ensure!(
            names.insert(normalized),
            "Duplicate custom theme name '{name}'"
        );
        let palette = parse_palette(&definition.colors)
            .with_context(|| format!("Invalid colors for theme '{name}'"))?;
        themes.push(NamedTheme { name, palette });
    }
    Ok(themes)
}

fn parse_palette(custom: &CustomTheme) -> anyhow::Result<Palette> {
    fn color(field: &str, value: &str) -> anyhow::Result<Color> {
        anyhow::ensure!(
            value.len() == 7
                && value.starts_with('#')
                && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
            "Custom theme field '{field}' must be a #RRGGBB color"
        );
        let hex = u32::from_str_radix(&value[1..], 16)?;
        Ok(Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
    }
    Ok(Palette {
        bg: color("bg", &custom.bg)?,
        panel: color("panel", &custom.panel)?,
        border: color("border", &custom.border)?,
        text: color("text", &custom.text)?,
        muted: color("muted", &custom.muted)?,
        accent: color("accent", &custom.accent)?,
        warning: color("warning", &custom.warning)?,
        selection: color("selection", &custom.selection)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> serde_json::Value {
        serde_json::from_str(include_str!("../custom-theme.example.json")).unwrap()
    }

    #[test]
    fn named_selection_survives_reordering_and_cycles_through_collection() {
        let mut themes = parse_custom(&serde_json::to_vec(&example()).unwrap()).unwrap();
        assert_eq!(Theme::Paper.next(themes.len()), Theme::Custom(0));
        assert_eq!(Theme::Custom(0).next(themes.len()), Theme::Custom(1));
        assert_eq!(Theme::Custom(1).next(themes.len()), Theme::Midnight);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("theme");
        Theme::Custom(1).save(&path, &themes).unwrap();
        themes.swap(0, 1);
        assert!(Theme::load(&path, &themes) == Theme::Custom(0));
        assert_eq!(Theme::load(&path, &themes).name(&themes), "Forest");
        themes.remove(0);
        assert!(Theme::load(&path, &themes) == Theme::Midnight);
    }

    #[test]
    fn legacy_palette_is_supported_and_invalid_collections_are_rejected() {
        let original = example();
        let legacy =
            parse_custom(&serde_json::to_vec(&original["themes"][0]["colors"]).unwrap()).unwrap();
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].name, "Custom");
        assert_eq!(legacy[0].palette.accent, Color::Rgb(125, 211, 252));
        for name in ["Ocean", "ocean", "Midnight", "", " bad ", "bad\nname"] {
            let mut invalid = original.clone();
            invalid["themes"][1]["name"] = name.into();
            assert!(parse_custom(&serde_json::to_vec(&invalid).unwrap()).is_err());
        }
        let mut invalid = original.clone();
        invalid["themes"][1]["colors"]["accent"] = "#GGGGGG".into();
        assert!(parse_custom(&serde_json::to_vec(&invalid).unwrap()).is_err());
        let mut invalid = original;
        invalid["themes"][1]["colors"]["extra"] = "#000000".into();
        assert!(parse_custom(&serde_json::to_vec(&invalid).unwrap()).is_err());
        assert!(parse_custom(br#"{"themes":[]}"#).is_err());
    }
}
