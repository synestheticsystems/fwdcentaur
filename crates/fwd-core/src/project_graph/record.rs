//! A record of several components. A record of fwd's is one entity, and one of its components
//! names its project: fwd's own model of the kind (`Task`, `Scope`), or, for a record built on the
//! Commons' models, which name no project, the [`Placement`] fwd puts on it. The graph reads a
//! record through the view of that component, alone or beside the views of its other components
//! ([`RecordViews`], [`Parts`]), by one family of reads and under one rule: a list reads the
//! components in one selection that carries the project, and a record read by its id is the
//! project's, or followed into whichever project it is in. A component that only some records
//! carry is read from the record ([`ProjectGraph::component_of`]), and a component other than the
//! one that names the project is changed through the view that names it
//! ([`ProjectTransaction::edit_part`]). A record built on the Commons' models is made placed in
//! its transaction's project, and given its other components before its id is first asked for
//! ([`ProjectTransaction::create_placed`], [`ProjectTransaction::add`]).

use super::{InProjectView, ProjectGraph, ProjectGraphError, ProjectTransaction};
use crate::model::Placement;
use ankurah::entity::LocalTrxEntity;
use ankurah::error::RetrievalError;
use ankurah::model::{ComponentViews, MutableBorrow};
use ankurah::{Model, View};
use ankurah_commons::cognition::IntentionView;
use ankurah_commons::git::RepositoryView;
use ankurah_commons::records::CreatedView;
use ankurah_commons::text::QuotationView;

/// What a read of the graph hands out for one record: the view that names the record's project,
/// alone (`TaskView`) or beside the views of the record's other components
/// (`(PlacementView, IntentionParts)`). A record must carry every component the read names to be
/// found by it.
pub trait RecordViews: ComponentViews + Clone + Send + Sync + 'static {
    /// The view that names the record's project.
    type Own: InProjectView;

    /// The view that names the record's project.
    fn own(&self) -> &Self::Own;

    /// The read that is `own` and no other view; none for a read that names other components.
    /// Ankurah reads a record by its id through one component, so the graph asks this to know
    /// whether that one read is the whole of it ([`ProjectGraph::get`]).
    fn from_own(own: Self::Own) -> Option<Self>;
}

impl<V: InProjectView> RecordViews for V {
    type Own = V;

    fn own(&self) -> &V {
        self
    }

    fn from_own(own: V) -> Option<V> {
        Some(own)
    }
}

impl<V: InProjectView, R: Parts> RecordViews for (V, R) {
    type Own = V;

    fn own(&self) -> &V {
        &self.0
    }

    fn from_own(_: V) -> Option<(V, R)> {
        None
    }
}

/// The views of a record's components other than the one that names its project: one component's
/// view (`RepositoryView`) or a tuple of them (`IntentionParts`). Each view a read names beside
/// the one that names the project is listed once, below, and none of them names a project: the
/// graph adds the project to a list's selection as a bare name, which Ankurah refuses where two
/// of a read's components declare it as different properties.
pub trait Parts: ComponentViews + Clone + Send + Sync + 'static {}

macro_rules! parts {
    ($($view:ty),* $(,)?) => {$(
        impl Parts for $view {}
    )*};
}

parts!(IntentionView, CreatedView, QuotationView, RepositoryView);

/// A tuple of parts is the parts of one record that a read names. A read may name up to eleven, so
/// with the component that names the project it reads at most twelve of a record's; the record may
/// carry more.
macro_rules! parts_of_tuples {
    ($first:ident, $($rest:ident),+) => {
        impl<$first: Parts, $($rest: Parts),+> Parts for ($first, $($rest),+) {}
        parts_of_tuples!($($rest),+);
    };
    ($last:ident) => {};
}
parts_of_tuples!(A, B, C, D, E, F, G, H, I, J, K);

impl ProjectGraph {
    /// The component `V` of the record `record` is a view of; none when the record does not carry
    /// it, as a record carries `Edited` only once edited and `Attribution` only when someone else
    /// wrote its words down.
    pub async fn component_of<V: View>(&self, record: &impl View) -> Result<Option<V>, RetrievalError> {
        // A view of a model the node has not bound is refused before it looks at the record.
        self.ctx.resolve_model_id::<V::Model>().await?;
        match V::from_entity(record.entity().clone()) {
            Ok(component) => Ok(Some(component)),
            Err(RetrievalError::MissingComponent { .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

impl ProjectTransaction {
    /// Makes a record of `model`, one of the Commons' models, placed in the transaction's project.
    /// Its other components are added with [`ProjectTransaction::add`] before its id is first
    /// asked for, so that the event that makes the record carries them all.
    pub async fn create_placed<'rec, 'trx: 'rec, M: Model>(
        &'trx self,
        model: &M,
    ) -> Result<MutableBorrow<'rec, M::Mutable>, ProjectGraphError> {
        // Bound before the record is made, so that nothing that can fail comes between making the
        // record and placing it.
        let placement = self.ctx.resolve_model_id::<Placement>().await.map_err(RetrievalError::from)?;
        let made = self.trx.create(model).await?;
        let record = ankurah::model::Mutable::entity(&*made);
        Placement { project: self.project() }.initialize_new_entity(record, placement, record.system_epoch())?;
        Ok(made)
    }

    /// Adds `component` to `record`, a record this transaction makes or changes, which must not
    /// carry it yet: a component's values once carried are changed through its own view.
    pub async fn add<M: Model>(&self, record: &LocalTrxEntity, component: &M) -> Result<(), ProjectGraphError> {
        let model = self.ctx.resolve_model_id::<M>().await.map_err(RetrievalError::from)?;
        if record.has_membership(&model) {
            return Err(ProjectGraphError::AlreadyCarried { label: M::descriptor().label });
        }
        Ok(component.initialize_new_entity(record, model, record.system_epoch())?)
    }
}
