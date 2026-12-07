mod cli;
mod otp;
mod theme;
mod vault;

use anyhow::{Context, Result};
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
        MouseEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap},
};
use std::{
    io,
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tui_input::{Input, backend::crossterm::EventHandler};
use vault::{Account, Unlocked};
use zeroize::{Zeroize, Zeroizing};

const IDLE: Duration = Duration::from_secs(120);
fn panel(title: impl Into<Line<'static>>, colors: &theme::Palette) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(colors.border))
        .style(Style::default().bg(colors.panel).fg(colors.text))
        .title(title)
}

fn key_hint(key: impl Into<String>, colors: &theme::Palette) -> Span<'static> {
    Span::styled(
        key.into(),
        Style::default()
            .fg(colors.accent)
            .bg(colors.selection)
            .add_modifier(Modifier::BOLD),
    )
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    )
}

fn large_code(code: &str) -> String {
    const DIGITS: [[&str; 3]; 10] = [
        ["█▀█", "█ █", "▀▀▀"],
        [" ▀█", "  █", "  ▀"],
        ["▀▀█", "█▀▀", "▀▀▀"],
        ["▀▀█", " ▀█", "▀▀▀"],
        ["█ █", "▀▀█", "  ▀"],
        ["█▀▀", "▀▀█", "▀▀▀"],
        ["█▀▀", "█▀█", "▀▀▀"],
        ["▀▀█", "  █", "  ▀"],
        ["█▀█", "█▀█", "▀▀▀"],
        ["█▀█", "▀▀█", "▀▀▀"],
    ];
    (0..3)
        .map(|row| {
            code.bytes()
                .enumerate()
                .map(|(index, digit)| {
                    let gap = if index == code.len() / 2 {
                        "   "
                    } else if index > 0 {
                        " "
                    } else {
                        ""
                    };
                    format!("{gap}{}", DIGITS[(digit - b'0') as usize][row])
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Unlock,
    Setup,
    Home,
    Add,
    Rename,
    Delete,
}

struct App {
    theme: theme::Theme,
    custom_themes: Vec<theme::NamedTheme>,
    path: PathBuf,
    unlocked: Option<Unlocked>,
    screen: Screen,
    label: Input,
    secret: Zeroizing<String>,
    confirm: Zeroizing<String>,
    field: usize,
    selected: usize,
    list: ListState,
    status: String,
    last_active: Instant,
    clipboard: Option<arboard::Clipboard>,
    copied: Option<(Zeroizing<String>, Instant)>,
    fields: Vec<Rect>,
    rows: Rect,
    buttons: Vec<(Rect, char)>,
}

impl App {
    fn new(path: PathBuf) -> Result<Self> {
        let exists = path.try_exists().context("Cannot access vault location")?;
        let (custom_themes, status) =
            match theme::load_custom(&path.with_file_name("custom-theme.json")) {
                Ok(custom) => (custom, String::new()),
                Err(error) => (Vec::new(), format!("{error:#}")),
            };
        let theme = theme::Theme::load(&path.with_file_name("theme"), &custom_themes);
        Ok(Self {
            theme,
            custom_themes,
            path,
            unlocked: None,
            screen: if exists {
                Screen::Unlock
            } else {
                Screen::Setup
            },
            label: Input::default(),
            secret: Zeroizing::new(String::new()),
            confirm: Zeroizing::new(String::new()),
            field: 0,
            selected: 0,
            list: ListState::default(),
            status,
            last_active: Instant::now(),
            clipboard: arboard::Clipboard::new().ok(),
            copied: None,
            fields: Vec::new(),
            rows: Rect::default(),
            buttons: Vec::new(),
        })
    }

    fn clear_inputs(&mut self) {
        self.secret.zeroize();
        self.confirm.zeroize();
        self.label = Input::default();
        self.field = 0;
    }

    fn palette(&self) -> theme::Palette {
        if let theme::Theme::Custom(index) = self.theme
            && let Some(custom) = self.custom_themes.get(index)
        {
            return custom.palette;
        }
        self.theme.palette()
    }

    fn clear_clipboard(&mut self) {
        if let Some((code, _)) = self.copied.take()
            && let Some(clipboard) = self.clipboard.as_mut()
        {
            match clipboard.get_text() {
                Ok(text) => {
                    let text = Zeroizing::new(text);
                    if text.as_str() == code.as_str() && clipboard.clear().is_err() {
                        self.status = "Could not clear clipboard; clear it manually.".into();
                    }
                }
                Err(_) => self.status = "Could not check clipboard; clear it manually.".into(),
            }
        }
    }

    fn lock(&mut self) {
        self.status = "Locked".into();
        self.clear_clipboard();
        self.unlocked = None;
        self.clear_inputs();
        self.screen = Screen::Unlock;
    }

    fn tick(&mut self) {
        if self
            .copied
            .as_ref()
            .is_some_and(|(_, when)| when.elapsed() >= Duration::from_secs(30))
        {
            self.clear_clipboard();
        }
        if self.unlocked.is_some() && self.last_active.elapsed() >= IDLE {
            self.lock();
        }
    }

    fn submit(&mut self) -> Result<()> {
        match self.screen {
            Screen::Setup | Screen::Unlock => {
                if self.screen == Screen::Setup {
                    if self.secret.chars().count() < 12 {
                        anyhow::bail!("Choose a master password with at least 12 characters");
                    }
                    if *self.secret != *self.confirm {
                        anyhow::bail!("Passwords do not match");
                    }
                }
                let result = if self.screen == Screen::Setup {
                    Unlocked::create(&self.secret).and_then(|vault| {
                        vault.save(&self.path, true)?;
                        Ok(vault)
                    })
                } else {
                    Unlocked::open(&self.path, &self.secret)
                };
                self.clear_inputs();
                self.unlocked = Some(result?);
                self.screen = Screen::Home;
                self.status = "Unlocked • auto-lock after 2 minutes of inactivity".into();
            }
            Screen::Add => {
                let label = self.label.value().trim();
                if label.is_empty() {
                    anyhow::bail!("Enter an account label");
                }
                let totp = otp::parse(self.secret.trim(), label)?;
                let vault = self.unlocked.as_mut().unwrap();
                vault.vault.accounts.push(Account {
                    label: label.into(),
                    uri: totp.get_url(),
                });
                if let Err(error) = vault.save(&self.path, false) {
                    vault.vault.accounts.pop();
                    return Err(error);
                }
                self.selected = vault.vault.accounts.len() - 1;
                self.clear_inputs();
                self.screen = Screen::Home;
                self.status = "Account added".into();
            }
            Screen::Rename => {
                let label = self.label.value().trim();
                if label.is_empty() {
                    anyhow::bail!("Enter an account label");
                }
                let vault = self.unlocked.as_mut().unwrap();
                let old =
                    std::mem::replace(&mut vault.vault.accounts[self.selected].label, label.into());
                if let Err(error) = vault.save(&self.path, false) {
                    vault.vault.accounts[self.selected].label = old;
                    return Err(error);
                }
                self.clear_inputs();
                self.screen = Screen::Home;
                self.status = "Account renamed".into();
            }
            Screen::Delete => {
                let vault = self.unlocked.as_mut().unwrap();
                let removed = vault.vault.accounts.remove(self.selected);
                if let Err(error) = vault.save(&self.path, false) {
                    vault.vault.accounts.insert(self.selected, removed);
                    return Err(error);
                }
                self.selected = self
                    .selected
                    .min(vault.vault.accounts.len().saturating_sub(1));
                self.screen = Screen::Home;
                self.status = "Account deleted".into();
            }
            Screen::Home => self.copy()?,
        }
        Ok(())
    }

    fn copy(&mut self) -> Result<()> {
        let Some(account) = self
            .unlocked
            .as_ref()
            .and_then(|v| v.vault.accounts.get(self.selected))
        else {
            return Ok(());
        };
        let totp = otp::parse(&account.uri, &account.label)?;
        let code = Zeroizing::new(
            totp.generate_current()
                .map_err(|_| anyhow::anyhow!("Check system clock"))?,
        );
        let clipboard = self
            .clipboard
            .as_mut()
            .context("Clipboard unavailable in this environment")?;
        clipboard
            .set_text(code.as_str())
            .context("Could not copy code")?;
        self.copied = Some((code, Instant::now()));
        self.status = "Code copied • clears after 30s if unchanged".into();
        Ok(())
    }

    fn navigate(&mut self, down: bool) {
        let len = self.unlocked.as_ref().map_or(0, |v| v.vault.accounts.len());
        if len > 0 {
            self.selected = if down {
                (self.selected + 1) % len
            } else {
                (self.selected + len - 1) % len
            };
        }
    }

    fn action(&mut self, key: char) -> Result<bool> {
        match key {
            '\t' => {
                return self.handle(Event::Key(event::KeyEvent::new(
                    KeyCode::F(2),
                    KeyModifiers::NONE,
                )));
            }
            'q' => return Ok(true),
            'c' => self.copy()?,
            'l' => self.lock(),
            'a' => {
                self.clear_inputs();
                self.screen = Screen::Add;
                self.status.clear();
            }
            'r' | 'd' => {
                if let Some(account) = self
                    .unlocked
                    .as_ref()
                    .and_then(|v| v.vault.accounts.get(self.selected))
                {
                    self.label = Input::new(account.label.clone());
                    self.screen = if key == 'r' {
                        Screen::Rename
                    } else {
                        Screen::Delete
                    };
                    self.field = 0;
                    self.status.clear();
                }
            }
            'j' => self.navigate(true),
            'k' => self.navigate(false),
            _ => {}
        }
        Ok(false)
    }

    fn handle(&mut self, event: Event) -> Result<bool> {
        if matches!(event, Event::Key(_) | Event::Mouse(_) | Event::Paste(_)) {
            self.last_active = Instant::now();
        }
        if let Event::Mouse(mouse) = event {
            if let MouseEventKind::Down(event::MouseButton::Left) = mouse.kind {
                let pos = (mouse.column, mouse.row).into();
                if let Some(index) = self.fields.iter().position(|r| r.contains(pos)) {
                    self.field = index;
                }
                if self.screen != Screen::Home
                    && let Some((_, key)) = self.buttons.iter().find(|(r, _)| r.contains(pos))
                {
                    if *key == '\n' {
                        self.submit()?;
                        return Ok(false);
                    }
                    return self.handle(Event::Key(event::KeyEvent::new(
                        KeyCode::Esc,
                        KeyModifiers::NONE,
                    )));
                }
                if self.screen == Screen::Home {
                    if self.rows.contains(pos) {
                        let index = self.list.offset() + (mouse.row - self.rows.y) as usize;
                        if index < self.unlocked.as_ref().unwrap().vault.accounts.len() {
                            self.selected = index;
                        }
                    }
                    if let Some((_, key)) = self.buttons.iter().find(|(r, _)| r.contains(pos)) {
                        return self.action(*key);
                    }
                }
            } else if self.screen == Screen::Home {
                match mouse.kind {
                    MouseEventKind::ScrollDown => self.navigate(true),
                    MouseEventKind::ScrollUp => self.navigate(false),
                    _ => {}
                }
            }
            return Ok(false);
        }
        let Event::Key(key) = event else {
            return Ok(false);
        };
        if key.kind == KeyEventKind::Release {
            return Ok(false);
        }
        if key.code == KeyCode::F(2) {
            self.theme = self.theme.next(self.custom_themes.len());
            self.theme
                .save(&self.path.with_file_name("theme"), &self.custom_themes)
                .context("Theme changed, but preference could not be saved")?;
            self.status = format!(
                "Theme: {} · F2 to switch",
                self.theme.name(&self.custom_themes)
            );
            return Ok(false);
        }
        if key.code == KeyCode::F(5) {
            let custom = theme::load_custom(&self.path.with_file_name("custom-theme.json"))
                .map_err(|error| anyhow::anyhow!("{error:#}"))?;
            anyhow::ensure!(
                !custom.is_empty(),
                "Create custom-theme.json beside your vault first (see README)"
            );
            let selected_name = self.theme.name(&self.custom_themes).to_string();
            let selected = custom
                .iter()
                .position(|theme| theme.name == selected_name)
                .unwrap_or(0);
            self.custom_themes = custom;
            self.theme = theme::Theme::Custom(selected);
            self.theme
                .save(&self.path.with_file_name("theme"), &self.custom_themes)
                .context("Custom theme loaded, but preference could not be saved")?;
            self.status = format!(
                "Loaded {} themes · {} · F2 switches",
                self.custom_themes.len(),
                self.theme.name(&self.custom_themes)
            );
            return Ok(false);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Ok(true);
        }
        if key.code == KeyCode::Esc {
            if self.unlocked.is_some() && self.screen != Screen::Home {
                self.clear_inputs();
                self.screen = Screen::Home;
                self.status.clear();
            } else if self.screen == Screen::Home {
                self.lock();
            } else {
                return Ok(true);
            }
            return Ok(false);
        }
        if self.screen == Screen::Home {
            match key.code {
                KeyCode::Char(c) => return self.action(c),
                KeyCode::Down => self.navigate(true),
                KeyCode::Up => self.navigate(false),
                KeyCode::Enter => self.copy()?,
                _ => {}
            }
            return Ok(false);
        }
        if key.code == KeyCode::Enter {
            if (self.screen == Screen::Setup || self.screen == Screen::Add) && self.field == 0 {
                self.field = 1;
            } else {
                self.submit()?;
            }
            return Ok(false);
        }
        if self.screen == Screen::Delete {
            return Ok(false);
        }
        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            let count = if matches!(self.screen, Screen::Add | Screen::Setup) {
                2
            } else {
                1
            };
            self.field = (self.field + 1) % count;
        } else if (self.screen == Screen::Add || self.screen == Screen::Rename) && self.field == 0 {
            if self.label.value().len() < 256 || !matches!(key.code, KeyCode::Char(_)) {
                self.label.handle_event(&Event::Key(key));
            }
        } else {
            let input = if self.screen == Screen::Setup && self.field == 1 {
                &mut self.confirm
            } else {
                &mut self.secret
            };
            match key.code {
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    input.zeroize()
                }
                KeyCode::Char(c)
                    if !c.is_control()
                        && !key
                            .modifiers
                            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    if input.len() + c.len_utf8() <= 4096 {
                        // Reserve once to avoid reallocating secret input on each keystroke.
                        if input.capacity() < 4096 {
                            input.reserve(4096);
                        }
                        input.push(c);
                    }
                }
                KeyCode::Backspace => {
                    // Wipe removed bytes, not just the logical string length.
                    if let Some((index, _)) = input.char_indices().next_back() {
                        let replacement = Zeroizing::new(input[..index].to_string());
                        input.zeroize();
                        input.push_str(&replacement);
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }

    fn draw(&mut self, frame: &mut Frame) {
        let colors = self.palette();
        self.fields.clear();
        self.buttons.clear();
        frame.render_widget(
            Block::default().style(Style::default().bg(colors.bg).fg(colors.text)),
            frame.area(),
        );
        if frame.area().width < 38 || frame.area().height < 24 {
            self.rows = Rect::default();
            frame.render_widget(
                Paragraph::new(
                    "RatOTP\n\nEnlarge your terminal to at least 38 × 24.\n\nCtrl+C to quit",
                )
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(colors.muted)),
                centered(frame.area(), 38, 8),
            );
            return;
        }
        let chunks = Layout::vertical([
            Constraint::Length(3),
            Constraint::Min(4),
            Constraint::Length(3),
            Constraint::Length(2),
        ])
        .margin(1)
        .split(frame.area());
        let header =
            Layout::horizontal([Constraint::Min(20), Constraint::Length(22)]).split(chunks[0]);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" ◈ ", Style::default().fg(colors.accent)),
                Span::styled(
                    "RAT",
                    Style::default()
                        .fg(colors.text)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "OTP",
                    Style::default()
                        .fg(colors.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled("  /  your private vault", Style::default().fg(colors.muted)),
            ])),
            header[0],
        );
        frame.render_widget(
            Paragraph::new(if self.unlocked.is_some() {
                "● UNLOCKED  ·  OFFLINE"
            } else {
                "● ENCRYPTED  ·  LOCAL"
            })
            .alignment(Alignment::Right)
            .style(Style::default().fg(colors.accent)),
            header[1],
        );
        if self.screen == Screen::Home {
            self.draw_home(frame, chunks[1], chunks[2]);
        } else {
            self.draw_form(frame, chunks[1]);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    key_hint(" Tab ", &colors),
                    Span::raw(" next  "),
                    key_hint(" Enter ", &colors),
                    Span::raw(" continue  "),
                    key_hint(" Esc ", &colors),
                    Span::raw(" back  "),
                    key_hint(" F2 ", &colors),
                    Span::raw(" theme"),
                ]))
                .wrap(Wrap { trim: false })
                .style(Style::default().fg(colors.muted)),
                chunks[2],
            );
        }
        frame.render_widget(
            Paragraph::new(if self.status.is_empty() {
                "  Local by design. Your secrets stay on this device."
            } else {
                self.status.as_str()
            })
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(colors.muted)),
            chunks[3],
        );
    }

    fn draw_home(&mut self, frame: &mut Frame, area: Rect, footer: Rect) {
        let colors = self.palette();
        let wide = area.width >= 82;
        let columns = if wide {
            Layout::horizontal([Constraint::Percentage(36), Constraint::Percentage(64)])
                .spacing(1)
                .split(area)
        } else {
            Layout::vertical([Constraint::Percentage(40), Constraint::Percentage(60)]).split(area)
        };
        let vault = &self.unlocked.as_ref().unwrap().vault;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs());
        let items: Vec<ListItem> = vault
            .accounts
            .iter()
            .enumerate()
            .map(|(index, account)| {
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!("{:02}  ", index + 1),
                        Style::default().fg(colors.muted),
                    ),
                    Span::raw(account.label.clone()),
                ]))
            })
            .collect();
        let block = panel(format!(" Accounts · {} ", items.len()), &colors);
        self.rows = block.inner(columns[0]);
        if items.is_empty() {
            frame.render_widget(
                Paragraph::new("\nNo accounts yet.\n\nPress a to get started.")
                    .wrap(Wrap { trim: true })
                    .block(block),
                columns[0],
            );
        } else {
            self.list.select(Some(self.selected));
            frame.render_stateful_widget(
                List::new(items)
                    .block(block)
                    .highlight_style(
                        Style::default()
                            .bg(colors.selection)
                            .fg(colors.accent)
                            .add_modifier(Modifier::BOLD),
                    )
                    .highlight_symbol(" ▎"),
                columns[0],
                &mut self.list,
            );
        }
        let detail = columns[1];
        let block = panel(" One-time password ", &colors);
        let inner = block.inner(detail);
        frame.render_widget(block, detail);
        if let Some(account) = vault.accounts.get(self.selected) {
            let content = centered(inner, 58, 13);
            let compact = content.height < 11;
            let sections = Layout::vertical([
                Constraint::Length(if compact { 1 } else { 2 }),
                Constraint::Length(if compact { 0 } else { 1 }),
                Constraint::Length(if compact { 1 } else { 4 }),
                Constraint::Length(if compact { 1 } else { 2 }),
                Constraint::Length(1),
                Constraint::Min(0),
            ])
            .split(content);
            frame.render_widget(
                Paragraph::new(account.label.as_str())
                    .alignment(Alignment::Center)
                    .style(
                        Style::default()
                            .fg(colors.text)
                            .add_modifier(Modifier::BOLD),
                    ),
                sections[0],
            );
            match (otp::parse(&account.uri, &account.label), now) {
                (Ok(totp), Ok(now)) => {
                    let remaining = totp.step - now % totp.step;
                    let color = if remaining <= 5 {
                        colors.warning
                    } else {
                        colors.accent
                    };
                    let code = totp.generate(now);
                    let grouped =
                        format!("{} {}", &code[..code.len() / 2], &code[code.len() / 2..]);
                    frame.render_widget(
                        Paragraph::new("VERIFICATION CODE")
                            .alignment(Alignment::Center)
                            .style(Style::default().fg(colors.muted)),
                        sections[1],
                    );
                    let display = if content.width >= 40 && sections[2].height >= 3 {
                        large_code(&code)
                    } else {
                        grouped
                    };
                    frame.render_widget(
                        Paragraph::new(display)
                            .alignment(Alignment::Center)
                            .style(Style::default().fg(color).add_modifier(Modifier::BOLD)),
                        sections[2],
                    );
                    frame.render_widget(
                        Paragraph::new(format!(
                            "Refreshes in {remaining:02}s  ·  {} digits",
                            totp.digits
                        ))
                        .alignment(Alignment::Center)
                        .style(Style::default().fg(colors.muted)),
                        sections[3],
                    );
                    frame.render_widget(
                        Gauge::default()
                            .ratio(remaining as f64 / totp.step as f64)
                            .gauge_style(Style::default().fg(color).bg(colors.border))
                            .label(""),
                        sections[4],
                    );
                    frame.render_widget(
                        Paragraph::new("c / Enter to copy  ·  clears after 30s")
                            .alignment(Alignment::Center)
                            .style(Style::default().fg(colors.muted)),
                        sections[5],
                    );
                }
                _ => frame.render_widget(
                    Paragraph::new(
                        "Unable to generate code.\nCheck this account and your system clock.",
                    )
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(colors.warning)),
                    inner,
                ),
            }
        } else {
            frame.render_widget(
                Paragraph::new(vec![
                    Line::styled(
                        "Your accounts, in one quiet place.",
                        Style::default()
                            .fg(colors.accent)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Line::raw(""),
                    Line::raw("Add a secret key from your provider"),
                    Line::raw("and your verification code will appear here."),
                    Line::raw(""),
                    Line::styled(
                        "Press [a] to add your first account",
                        Style::default().fg(colors.accent),
                    ),
                ])
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true }),
                centered(inner, 50, 7),
            );
        }
        let theme_label = format!(" {}", self.theme.name(&self.custom_themes));
        let mut x = footer.x;
        let mut y = footer.y;
        for (key, title, action) in [
            ("a", " Add", 'a'),
            ("c", " Copy", 'c'),
            ("r", " Rename", 'r'),
            ("d", " Delete", 'd'),
            ("l", " Lock", 'l'),
            ("q", " Quit", 'q'),
            ("F2", theme_label.as_str(), '\t'),
        ] {
            let width = (Line::from(format!(" {key} {title}")).width() as u16).min(footer.width);
            if x + width > footer.right() {
                x = footer.x;
                y += 1;
            }
            if y >= footer.bottom() {
                break;
            }
            let rect = Rect::new(x, y, width, 1);
            frame.render_widget(
                Paragraph::new(Line::from(vec![
                    key_hint(format!(" {key} "), &colors),
                    Span::styled(title.to_string(), Style::default().fg(colors.muted)),
                ])),
                rect,
            );
            self.buttons.push((rect, action));
            x += width + 2;
        }
    }

    fn draw_form(&mut self, frame: &mut Frame, area: Rect) {
        let colors = self.palette();
        let (title, description, action) = match self.screen {
            Screen::Setup => (
                "Create your vault",
                "Choose a master password of 12+ characters.\nKeep it safe — there is no password recovery.",
                "Create vault",
            ),
            Screen::Unlock => (
                "Welcome back",
                "Your vault is encrypted and ready.\nEnter your master password to unlock.",
                "Unlock vault",
            ),
            Screen::Add => (
                "Add an account",
                "Give your account a recognizable name.\nPaste a Base32 secret or otpauth:// URI below.",
                "Save account",
            ),
            Screen::Rename => (
                "A fresh name",
                "Choose a label you can recognize at a glance.",
                "Save name",
            ),
            Screen::Delete => (
                "Delete this account?",
                "This removes its secret from your vault.\nMake sure you have another way to sign in.",
                "Delete account",
            ),
            Screen::Home => ("", "", ""),
        };
        let card = centered(area, 66, 18);
        let block = panel(format!(" {title} "), &colors);
        let inner = block.inner(card);
        frame.render_widget(block, card);
        let compact = inner.height < 14;
        let chunks = Layout::vertical([
            Constraint::Length(if compact { 2 } else { 4 }),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(0),
        ])
        .horizontal_margin(1)
        .split(inner);
        frame.render_widget(
            Paragraph::new(description)
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(colors.muted)),
            chunks[0],
        );
        let buttons = Layout::horizontal([Constraint::Percentage(65), Constraint::Percentage(35)])
            .spacing(1)
            .split(chunks[3]);
        let button_color = if self.screen == Screen::Delete {
            colors.warning
        } else {
            colors.accent
        };
        frame.render_widget(
            Paragraph::new(format!("↵ {action}"))
                .alignment(Alignment::Center)
                .style(
                    Style::default()
                        .fg(button_color)
                        .add_modifier(Modifier::BOLD),
                )
                .block(panel("", &colors).border_style(Style::default().fg(button_color))),
            buttons[0],
        );
        frame.render_widget(
            Paragraph::new("Esc Back")
                .alignment(Alignment::Center)
                .block(panel("", &colors)),
            buttons[1],
        );
        self.buttons.push((buttons[0], '\n'));
        self.buttons.push((buttons[1], '\x1b'));
        if self.screen == Screen::Delete {
            frame.render_widget(
                Paragraph::new(self.label.value())
                    .alignment(Alignment::Center)
                    .style(
                        Style::default()
                            .fg(colors.warning)
                            .add_modifier(Modifier::BOLD),
                    ),
                chunks[1],
            );
            return;
        }
        let count = if matches!(self.screen, Screen::Setup | Screen::Add) {
            2
        } else {
            1
        };
        for index in 0..count {
            let rect = chunks[index + 1];
            self.fields.push(rect);
            let is_label = matches!(self.screen, Screen::Add | Screen::Rename) && index == 0;
            let name = if is_label {
                "Account label"
            } else if self.screen == Screen::Setup && index == 1 {
                "Confirm password"
            } else if self.screen == Screen::Add {
                "Secret key / URI"
            } else {
                "Master password"
            };
            let inner_width = rect.width.saturating_sub(2).max(1) as usize;
            let (text, scroll, cursor) = if is_label {
                let scroll = self.label.visual_scroll(inner_width.saturating_sub(1));
                (
                    self.label.value().to_owned(),
                    scroll,
                    self.label.visual_cursor().saturating_sub(scroll),
                )
            } else {
                let value = if self.screen == Screen::Setup && index == 1 {
                    &self.confirm
                } else {
                    &self.secret
                };
                let len = value.chars().count().min(inner_width.saturating_sub(1));
                ("*".repeat(len), 0, len)
            };
            let color = if self.field == index {
                colors.accent
            } else {
                colors.border
            };
            frame.render_widget(
                Paragraph::new(text).scroll((0, scroll as u16)).block(
                    panel(format!(" {name} "), &colors).border_style(Style::default().fg(color)),
                ),
                rect,
            );
            if self.field == index && rect.width > 2 && rect.height > 2 {
                frame.set_cursor_position((
                    rect.x + 1 + cursor.min(inner_width - 1) as u16,
                    rect.y + 1,
                ));
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.clear_clipboard();
    }
}

struct TerminalGuard;
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            LeaveAlternateScreen,
            event::DisableBracketedPaste
        );
    }
}

fn run(terminal: &mut DefaultTerminal, app: &mut App) -> Result<()> {
    loop {
        app.tick();
        terminal.draw(|frame| app.draw(frame))?;
        if event::poll(Duration::from_millis(200))? {
            let event = event::read()?;
            // Bracketed paste is handled as text only: pasted newlines cannot submit forms.
            if let Event::Paste(text) = event {
                let text = Zeroizing::new(text);
                app.last_active = Instant::now();
                if !matches!(app.screen, Screen::Home | Screen::Delete) {
                    for c in text.chars().filter(|c| !c.is_control()) {
                        app.handle(Event::Key(event::KeyEvent::new(
                            KeyCode::Char(c),
                            KeyModifiers::NONE,
                        )))?;
                    }
                }
                continue;
            }
            match app.handle(event) {
                Ok(true) => break,
                Ok(false) => {}
                Err(error) => app.status = format!("{error}"),
            }
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    use clap::Parser;
    let cli = cli::Cli::parse();
    let path = cli.path()?;
    let _vault_lock = vault::lock_directory(&path)?;
    if cli.execute(&path)? {
        return Ok(());
    }
    let mut app = App::new(path)?;
    enable_raw_mode()?;
    let _guard = TerminalGuard;
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        EnableMouseCapture,
        event::EnableBracketedPaste
    )?;
    let mut terminal = DefaultTerminal::new(ratatui::backend::CrosstermBackend::new(io::stdout()))?;
    terminal.clear()?;
    run(&mut terminal, &mut app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn account_lifecycle_and_idle_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.bin");
        let mut app = App::new(path.clone()).unwrap();
        app.clipboard = None;
        app.secret.push_str("long test password");
        app.confirm.push_str("long test password");
        app.submit().unwrap();
        assert!(app.secret.is_empty() && app.confirm.is_empty());
        app.action('a').unwrap();
        app.label = Input::new("Example".into());
        app.secret.push_str("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        app.submit().unwrap();
        assert_eq!(app.unlocked.as_ref().unwrap().vault.accounts.len(), 1);
        app.action('r').unwrap();
        app.label = Input::new("Renamed".into());
        app.submit().unwrap();
        app.last_active = Instant::now() - IDLE;
        app.tick();
        assert!(app.unlocked.is_none());
        assert!(app.screen == Screen::Unlock);
        app.secret.push_str("long test password");
        app.submit().unwrap();
        assert_eq!(
            app.unlocked.as_ref().unwrap().vault.accounts[0].label,
            "Renamed"
        );
        app.action('d').unwrap();
        app.submit().unwrap();
        assert!(
            Unlocked::open(&path, "long test password")
                .unwrap()
                .vault
                .accounts
                .is_empty()
        );
    }

    #[test]
    fn forms_mask_secrets_and_render_small_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(dir.path().join("vault.bin")).unwrap();
        app.secret.push_str("NEVER-RENDER-THIS");
        app.confirm.push_str("NEVER-RENDER-THIS");
        for (width, height) in [(80, 24), (20, 8), (1, 1)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| app.draw(frame)).unwrap();
            let rendered = format!("{:?}", terminal.backend().buffer());
            assert!(!rendered.contains("NEVER-RENDER-THIS"));
        }
    }

    #[test]
    fn vault_lock_rejects_second_instance() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault.bin");
        let first = vault::lock_directory(&path).unwrap();
        assert!(vault::lock_directory(&path).is_err());
        drop(first);
        assert!(vault::lock_directory(&path).is_ok());
    }
}
