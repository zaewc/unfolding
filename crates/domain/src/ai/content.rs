//! Multi-part (text + image) request content (#242). Image bytes may be a user's
//! private document, so no `Debug` or error here ever prints them. Nothing sends
//! images by default: callers opt in per request and pass the caps and credits.

use std::fmt;
use std::time::Duration;

use super::Role;

pub const PNG: &str = "image/png";
pub const JPEG: &str = "image/jpeg";
pub const WEBP: &str = "image/webp";
/// Media types the OpenAI-compatible `image_url` parts of flash-next accept.
pub const STANDARD_MEDIA_TYPES: &[&str] = &[PNG, JPEG, WEBP];

#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub media_type: String,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Image({}, {} bytes)", self.media_type, self.bytes.len())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum ContentPart {
    Text(String),
    Image(Image),
}

impl fmt::Debug for ContentPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => write!(f, "Text({} bytes)", text.len()),
            Self::Image(image) => image.fmt(f),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct PartsMessage {
    pub role: Role,
    pub parts: Vec<ContentPart>,
}

impl fmt::Debug for PartsMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}{:?}", self.role, self.parts)
    }
}

/// Like `ChatRequest`, but a message holds parts.
#[derive(Debug, Clone)]
pub struct PartsRequest {
    pub model: String,
    pub messages: Vec<PartsMessage>,
    pub max_tokens: u32,
    pub enable_thinking: bool,
    pub timeout: Duration,
}

/// Limits supplied by the caller's configuration; there are no defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageCaps {
    pub max_images: usize,
    pub max_image_bytes: usize,
    pub allowed_media_types: &'static [&'static str],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentError {
    EmptyMessage,
    TooManyImages,
    ImageTooLarge,
    EmptyImage,
    UnsupportedMediaType,
    ImageRoleNotAllowed,
}

impl ContentError {
    /// Stable code for user guidance and logs.
    pub fn code(self) -> &'static str {
        match self {
            Self::EmptyMessage => "ai_content_empty",
            Self::TooManyImages => "ai_image_too_many",
            Self::ImageTooLarge => "ai_image_too_large",
            Self::EmptyImage => "ai_image_empty",
            Self::UnsupportedMediaType => "ai_image_media_type",
            Self::ImageRoleNotAllowed => "ai_image_role",
        }
    }
}

impl PartsRequest {
    pub fn image_count(&self) -> usize {
        self.images().count()
    }

    fn images(&self) -> impl Iterator<Item = &Image> {
        self.messages
            .iter()
            .flat_map(|message| &message.parts)
            .filter_map(|part| match part {
                ContentPart::Image(image) => Some(image),
                ContentPart::Text(_) => None,
            })
    }

    /// Images are only accepted in user messages, within the caps.
    pub fn validate(&self, caps: &ImageCaps) -> Result<(), ContentError> {
        for message in &self.messages {
            if message.parts.is_empty() {
                return Err(ContentError::EmptyMessage);
            }
            let has_image = message
                .parts
                .iter()
                .any(|part| matches!(part, ContentPart::Image(_)));
            if has_image && message.role != Role::User {
                return Err(ContentError::ImageRoleNotAllowed);
            }
        }
        if self.image_count() > caps.max_images {
            return Err(ContentError::TooManyImages);
        }
        for image in self.images() {
            if !caps
                .allowed_media_types
                .contains(&image.media_type.as_str())
            {
                return Err(ContentError::UnsupportedMediaType);
            }
            if image.bytes.is_empty() {
                return Err(ContentError::EmptyImage);
            }
            if image.bytes.len() > caps.max_image_bytes {
                return Err(ContentError::ImageTooLarge);
            }
        }
        Ok(())
    }

    /// Text bytes only; image bytes are not tokens and are priced per image.
    pub fn text_bytes(&self) -> u64 {
        self.messages
            .iter()
            .flat_map(|message| &message.parts)
            .map(|part| match part {
                ContentPart::Text(text) => text.len() as u64,
                ContentPart::Image(_) => 0,
            })
            .fold(0, u64::saturating_add)
    }
}
