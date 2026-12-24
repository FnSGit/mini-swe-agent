pub mod load;

use crate::inspector::load::{Trajectory, get_content_string, load_trajectory, sanitize_text};
use anyhow::{Context, Result};
use crossterm::cursor;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use ratatui::{Frame, Terminal};
use std::io;
use std::path::PathBuf;
use std::time::Duration;

pub struct InspectorState {
    pub trajectories: Vec<Trajectory>,
    pub i_trajectory: usize,
    pub i_step: usize,
    pub scroll: u16,
    pub show_reasoning: bool,
}

impl InspectorState {
    pub fn new(trajectories: Vec<Trajectory>) -> Self {
        Self {
            trajectories,
            i_trajectory: 0,
            i_step: 0,
            scroll: 0,
            show_reasoning: true,
        }
    }

    pub fn current(&self) -> Option<&Trajectory> {
        self.trajectories.get(self.i_trajectory)
    }

    pub fn n_steps(&self) -> usize {
        self.current()
            .map(|trajectory| trajectory.steps.len())
            .unwrap_or(0)
    }

    pub fn next_step(&mut self) {
        if self.n_steps() > 0 {
            self.i_step = (self.i_step + 1).min(self.n_steps() - 1);
            self.scroll = 0;
        }
    }

    pub fn previous_step(&mut self) {
        self.i_step = self.i_step.saturating_sub(1);
        self.scroll = 0;
    }

    pub fn first_step(&mut self) {
        self.i_step = 0;
        self.scroll = 0;
    }

    pub fn last_step(&mut self) {
        self.i_step = self.n_steps().saturating_sub(1);
        self.scroll = 0;
    }

    pub fn next_trajectory(&mut self) {
        if !self.trajectories.is_empty() {
            self.i_trajectory = (self.i_trajectory + 1).min(self.trajectories.len() - 1);
            self.i_step = 0;
            self.scroll = 0;
        }
    }

    pub fn previous_trajectory(&mut self) {
        self.i_trajectory = self.i_trajectory.saturating_sub(1);
        self.i_step = 0;
        self.scroll = 0;
    }

    pub fn title(&self) -> String {
        match self.current() {
            Some(trajectory) if !trajectory.steps.is_empty() => format!(
                "Trajectory {}/{} - {} - Step {}/{}",
                self.i_trajectory + 1,
                self.trajectories.len(),
                trajectory
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("unknown"),
                self.i_step + 1,
                trajectory.steps.len()
            ),
            _ => "Trajectory Inspector - No Data".to_string(),
        }
    }

    pub fn content_lines(&self) -> Vec<Line<'static>> {
        let Some(trajectory) = self.current() else {
            return vec![Line::from("No trajectory loaded or empty trajectory")];
        };
        let Some(step) = trajectory.steps.get(self.i_step) else {
            return vec![Line::from("No trajectory loaded or empty trajectory")];
        };
        let mut lines = Vec::new();
        for message in step {
            let role = message
                .get("role")
                .or_else(|| message.get("type"))
                .and_then(|value| value.as_str())
                .unwrap_or("unknown");
            lines.push(Line::from(Span::styled(
                role.to_uppercase(),
                Style::default().fg(Color::Yellow),
            )));
            for line in get_content_string(message).lines() {
                lines.push(Line::from(sanitize_text(line)));
            }
            if self.show_reasoning
                && role.eq_ignore_ascii_case("assistant")
                && let Some(reasoning) = message
                    .get("reasoning_content")
                    .and_then(|value| value.as_str())
            {
                lines.push(Line::from(Span::styled(
                    "REASONING",
                    Style::default().fg(Color::Cyan),
                )));
                for line in reasoning.lines() {
                    lines.push(Line::from(sanitize_text(line)));
                }
            }
            lines.push(Line::from(""));
        }
        lines
    }
}

pub fn draw_ui(frame: &mut Frame, state: &InspectorState) {
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(frame.size());
    let paragraph = Paragraph::new(Text::from(state.content_lines()))
        .block(Block::default().borders(Borders::ALL).title(state.title()))
        .wrap(Wrap { trim: false })
        .scroll((state.scroll, 0));
    frame.render_widget(paragraph, areas[0]);
    frame.render_widget(
        Paragraph::new("l/right next step  h/left previous  0 first  $ last  L/H trajectory  j/k scroll  q quit"),
        areas[1],
    );
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    state: &mut InspectorState,
) -> Result<()> {
    loop {
        terminal.draw(|frame| draw_ui(frame, state))?;
        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => break,
                KeyCode::Right | KeyCode::Char('l') => state.next_step(),
                KeyCode::Left | KeyCode::Char('h') => state.previous_step(),
                KeyCode::Char('0') => state.first_step(),
                KeyCode::Char('$') => state.last_step(),
                KeyCode::Char('L') => state.next_trajectory(),
                KeyCode::Char('H') => state.previous_trajectory(),
                KeyCode::Char('j') | KeyCode::Down => state.scroll = state.scroll.saturating_add(1),
                KeyCode::Char('k') | KeyCode::Up => state.scroll = state.scroll.saturating_sub(1),
                KeyCode::Char('r') => state.show_reasoning = !state.show_reasoning,
                _ => {}
            }
        }
    }
    Ok(())
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen, cursor::Show);
    }
}

pub fn run(paths: &[PathBuf], show_reasoning: bool) -> Result<()> {
    let mut trajectories = Vec::new();
    for path in paths {
        let trajectory =
            load_trajectory(path).with_context(|| format!("Error loading {}", path.display()))?;
        trajectories.push(trajectory);
    }
    let mut state = InspectorState::new(trajectories);
    state.show_reasoning = show_reasoning;
    enable_raw_mode()?;
    let _guard = TerminalGuard;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let result = event_loop(&mut terminal, &mut state);
    terminal.show_cursor()?;
    result
}
