use std::future::Future;
use std::pin::Pin;

use ankurah::core::schema::registration::RegistrationError;
use ankurah::core::types::ComponentStructDescriptor;
use ankurah::{proto, Component, ComponentId, Context};

use super::NewStoreError;

type Resolved<'a> = Pin<Box<dyn Future<Output = Result<ComponentId, RegistrationError>> + 'a>>;

/// A component whose definitions were made outside a node and are the same records in every store. The engine
/// writes them itself where the component is first used, for which it must have the type.
#[derive(Debug, Clone, Copy)]
pub struct MintedComponent {
    pub descriptor: &'static ComponentStructDescriptor,
    mint: &'static [u8],
    resolve: for<'a> fn(&'a Context) -> Resolved<'a>,
}

impl MintedComponent {
    /// # Panics
    /// Where `C` has no mint.
    pub fn of<C: Component + 'static>() -> Self {
        let descriptor = C::descriptor();
        let mint = descriptor.minted.unwrap_or_else(|| panic!("{} has no mint", descriptor.label));
        Self { descriptor, mint, resolve: |context| Box::pin(context.resolve_model_id::<C>()) }
    }

    /// The creation events of its definitions, each of which is all of its record.
    pub fn definitions(&self) -> Vec<proto::Event> {
        bincode::deserialize(self.mint).expect("a mint is a list of creation events")
    }

    /// Has the store that `context` is over hold the definitions.
    pub(super) async fn install(&self, context: &Context) -> Result<(), NewStoreError> {
        (self.resolve)(context)
            .await
            .map(|_| ())
            .map_err(|error| NewStoreError::Definitions { component: self.descriptor.label, error: Box::new(error) })
    }
}
