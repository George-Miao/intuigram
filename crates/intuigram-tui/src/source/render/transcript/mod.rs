use super::*;

mod media;
mod media_image;
pub(in crate::source) use media_image::render_popup_image;
mod message;
mod rich_text;
mod service;
mod window;

use message::{MessageComponent, MessageLayout, message_lines};
use window::{transcript_window, unread_boundary_index};

struct RenderedMessage {
    lines: Vec<Line<'static>>,
    inline_media_start: Option<usize>,
}

impl RenderedMessage {
    fn len(&self) -> usize {
        self.lines.len()
    }

    fn visible_start(&self, height: usize) -> usize {
        let last_start = self.lines.len().saturating_sub(height);
        self.inline_media_start
            .unwrap_or(last_start)
            .min(last_start)
    }

    fn into_visible(self, height: usize) -> Vec<Line<'static>> {
        if self.lines.len() <= height {
            return self.lines;
        }
        let start = self.visible_start(height);
        self.lines.into_iter().skip(start).take(height).collect()
    }
}

pub(in crate::source) fn render_transcript(
    frame: &mut Frame<'_>,
    area: Rect,
    view: &View,
    focused: bool,
    options: ViewOptions,
    semantics: &mut Vec<SemanticNode>,
    graphics: &mut GraphicsFrame,
) {
    let mode = options.mode;
    frame.render_widget(Paragraph::new("").style(surface_style(focused)), area);
    let area = mode.padded(area);
    let content_width = area.width.min(options.message_max_width.get());
    semantics.push(SemanticNode {
        role: SemanticRole::Transcript,
        name: "Transcript".to_owned(),
        description: None,
        domain_id: None,
        action: None,
        delivery: None,
        active: false,
        selected: false,
        focused,
        bounds: area,
    });
    let account_loading = view.connection == ConnectionState::Connecting
        && view.active_chat.is_none()
        && view.chats.is_empty();
    if (view.chat_loading == ChatLoadingState::Fresh || account_loading) && view.messages.is_empty()
    {
        render_fresh_loading(frame, area, view, focused);
        return;
    }
    let unread = unread_boundary_index(view);
    let rendered_messages = view
        .messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            let previous = index
                .checked_sub(1)
                .and_then(|previous| view.messages.get(previous));
            let next = view.messages.get(index + 1);
            message_lines(
                view,
                index,
                message,
                MessageLayout {
                    focused,
                    mode,
                    unread: unread == Some(index),
                    content_width,
                    transcript_width: area.width,
                    available_height: area.height,
                    grouped_with_previous: mode == ViewMode::Default
                        && previous.is_some_and(|previous| messages_group(previous, message)),
                    grouped_with_next: mode == ViewMode::Default
                        && next.is_some_and(|next| messages_group(message, next)),
                    date_boundary: !message.details.date_label.is_empty()
                        && previous.is_none_or(|previous| {
                            previous.details.date_label != message.details.date_label
                        }),
                },
                graphics,
            )
        })
        .collect::<Vec<_>>();
    let heights = rendered_messages
        .iter()
        .map(|message| u16::try_from(message.len()).unwrap_or(u16::MAX))
        .collect::<Vec<_>>();
    let anchor = view
        .active_message
        .or(view.transcript_anchor)
        .unwrap_or_else(|| view.messages.len().saturating_sub(1));
    let range = transcript_window(&heights, Some(anchor), area.height);
    let message_area = bottom_aligned_area(area, range.clone(), &heights);
    render_semantics(
        message_area,
        view,
        focused,
        range.clone(),
        &rendered_messages,
        anchor,
        semantics,
    );
    let items = rendered_messages
        .into_iter()
        .enumerate()
        .skip(range.start)
        .take(range.len())
        .map(|(index, message)| {
            if index == anchor {
                ListItem::new(message.into_visible(usize::from(message_area.height)))
            } else {
                ListItem::new(message.lines)
            }
        });
    frame.render_widget(List::new(items).style(surface_style(focused)), message_area);
}

fn bottom_aligned_area(area: Rect, range: std::ops::Range<usize>, heights: &[u16]) -> Rect {
    let content_height = heights[range]
        .iter()
        .copied()
        .fold(0_u16, u16::saturating_add)
        .min(area.height);
    Rect::new(
        area.x,
        area.bottom().saturating_sub(content_height),
        area.width,
        content_height,
    )
}

fn render_fresh_loading(frame: &mut Frame<'_>, area: Rect, view: &View, focused: bool) {
    let label = if view.connection == ConnectionState::Connecting
        && view.active_chat.is_none()
        && view.chats.is_empty()
    {
        "loading account"
    } else {
        "syncing chat"
    };
    let lines = fresh_loading_lines(area, view.animation_frame, label);
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .min(area.height);
    let centered = Rect::new(
        area.x,
        area.y
            .saturating_add(area.height.saturating_sub(height) / 2),
        area.width,
        height,
    );
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .style(surface_style(focused)),
        centered,
    );
}

fn fresh_loading_lines(area: Rect, frame: u8, label: &'static str) -> Vec<Line<'static>> {
    if area.width < 40 {
        return vec![Line::from(effort_spans("loading", frame))];
    }

    let triangle = loading_triangle(frame);
    match area.height {
        0 => Vec::new(),
        1 => vec![triangle[1].clone()],
        2 => vec![triangle[1].clone(), Line::from(effort_spans(label, frame))],
        3 => vec![
            triangle[0].clone(),
            triangle[1].clone(),
            Line::from(effort_spans(label, frame)),
        ],
        4 => triangle
            .into_iter()
            .chain([Line::from(effort_spans(label, frame))])
            .collect(),
        _ => [Line::styled(
            "INTUIGRAM",
            Style::default().fg(PRIMARY).add_modifier(Modifier::BOLD),
        )]
        .into_iter()
        .chain(triangle)
        .chain([Line::from(effort_spans(label, frame))])
        .collect(),
    }
}

fn loading_triangle(frame: u8) -> [Line<'static>; 3] {
    // Expanded from the MIT-licensed `Triangle` spinner in FGRibreau/spinners:
    // https://github.com/FGRibreau/spinners
    const FRAMES: [[&str; 3]; 4] = [
        ["  ◢", " ◢◢", "◢◢◢"],
        ["◣  ", "◣◣ ", "◣◣◣"],
        ["◤◤◤", " ◤◤", "  ◤"],
        ["◥◥◥", "◥◥ ", "◥  "],
    ];
    FRAMES[usize::from(frame) % FRAMES.len()].map(|row| {
        Line::styled(
            row,
            Style::default().fg(PRIMARY).add_modifier(Modifier::BOLD),
        )
    })
}

fn render_semantics(
    area: Rect,
    view: &View,
    focused: bool,
    range: std::ops::Range<usize>,
    rendered_messages: &[RenderedMessage],
    anchor: usize,
    semantics: &mut Vec<SemanticNode>,
) {
    let mut y = area.y;
    for (offset, message) in view.messages[range.clone()].iter().enumerate() {
        let index = range.start + offset;
        let rendered_height = u16::try_from(rendered_messages[index].len()).unwrap_or(u16::MAX);
        let height = rendered_height.min(area.bottom().saturating_sub(y));
        let visible_start = if index == anchor {
            rendered_messages[index].visible_start(usize::from(area.height))
        } else {
            0
        };
        semantics.push(SemanticNode {
            role: SemanticRole::Message,
            name: message.body.clone(),
            description: Some(message.sender.clone()),
            domain_id: Some(message.id.0),
            action: None,
            delivery: Some(message.delivery),
            active: view.active_message == Some(index),
            selected: view.selected_messages.contains(&message.id),
            focused,
            bounds: Rect::new(area.x, y, area.width, height),
        });
        if let Some(media) = &message.details.media {
            let has_loaded_image = active_chat(view).is_some_and(|chat| {
                view.media_previews
                    .iter()
                    .any(|preview| preview.chat == chat && preview.message == message.id)
            });
            semantics.push(SemanticNode {
                role: SemanticRole::MediaCard,
                name: media.title.clone(),
                description: Some(media.display_description()),
                domain_id: Some(message.id.0),
                action: has_loaded_image.then_some(Action::OpenImage),
                delivery: None,
                active: view.active_message == Some(index),
                selected: view.selected_messages.contains(&message.id),
                focused,
                bounds: {
                    let offset = rendered_messages[index]
                        .inline_media_start
                        .map_or(2, |start| {
                            start.saturating_add(1).saturating_sub(visible_start)
                        });
                    let offset = u16::try_from(offset).unwrap_or(u16::MAX).min(height);
                    Rect::new(
                        area.x,
                        y.saturating_add(offset),
                        area.width,
                        height.saturating_sub(offset),
                    )
                },
            });
        }
        y = y.saturating_add(rendered_height);
    }
}

fn media_preview(
    view: &View,
    message: intuigram_lib::MessageId,
) -> Option<&intuigram_lib::InlineImage> {
    let chat = active_chat(view)?;
    view.downloads
        .iter()
        .find(|download| download.chat == chat && download.message == message)
        .and_then(|download| download.preview.as_ref())
        .or_else(|| {
            view.media_previews
                .iter()
                .find(|preview| preview.chat == chat && preview.message == message)
                .map(|preview| &preview.image)
        })
}

fn media_preview_is_loading(view: &View, message: intuigram_lib::MessageId) -> bool {
    let Some(chat) = active_chat(view) else {
        return false;
    };
    view.media_preview_loads
        .iter()
        .any(|loading| loading.chat == chat && loading.message == message)
}

fn active_chat(view: &View) -> Option<intuigram_lib::ChatId> {
    view.active_chat
        .and_then(|index| view.chats.get(index))
        .map(|chat| chat.id)
}

fn messages_group(previous: &MessageView, current: &MessageView) -> bool {
    previous.sender == current.sender
        && previous.direction == current.direction
        && previous.details.date_label == current.details.date_label
        && previous.details.service.is_none()
        && current.details.service.is_none()
        && current.details.forwarded_from.is_none()
}

fn album_position(view: &View, index: usize, album: Option<i64>) -> media::AlbumPosition {
    let Some(album) = album else {
        return media::AlbumPosition::None;
    };
    let before = index
        .checked_sub(1)
        .and_then(|index| view.messages.get(index));
    let after = view.messages.get(index + 1);
    media::AlbumPosition::from_neighbors(
        before.is_some_and(|message| message.details.album_id == Some(album)),
        after.is_some_and(|message| message.details.album_id == Some(album)),
    )
}
