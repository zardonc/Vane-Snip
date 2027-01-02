//! Host adapters implement these boundaries; they are not feature implementations.
use std::path::Path;

#[derive(Clone)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
pub struct RecognizedText {
    pub text: String,
}

pub trait RasterRenderer {
    type Error;
    fn render(&self, source: &Raster, vector_document: &[u8]) -> Result<Raster, Self::Error>;
}
pub trait TextRecognizer {
    type Error;
    fn recognize(&self, image: &Raster) -> Result<RecognizedText, Self::Error>;
}
pub trait TranslationClient {
    type Error;
    fn translate(&self, text: &str, target_language: &str) -> Result<String, Self::Error>;
}
pub trait SecretStore {
    type Error;
    fn load(&self, slot: &str) -> Result<Option<Vec<u8>>, Self::Error>;
    fn save(&self, slot: &str, secret: &[u8]) -> Result<(), Self::Error>;
}
pub trait ConfigurationStore {
    type Error;
    fn open(directory: &Path) -> Result<Self, Self::Error>
    where
        Self: Sized;
}
pub trait McpService {
    type Error;
    fn start(&mut self, loopback_port: u16) -> Result<(), Self::Error>;
    fn stop(&mut self);
}
