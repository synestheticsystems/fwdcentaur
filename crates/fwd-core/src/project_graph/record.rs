//! A record of several components. A record of fwd's is one entity, and one of its components names
//! its project: fwd's own component of the kind (`Task`, `Scope`), or, where none of the kind's
//! components names one, as an intention's, a memory's and a message's do not, the
//! [`Placement`](crate::model::Placement) fwd puts on it. The graph reads a record through the view
//! of that component, alone or beside the views of its other components ([`RecordViews`],
//! [`Parts`]), by one family of reads and under one rule: a list reads the components in one
//! selection that carries the project, and a record read by its id is the project's, or followed
//! into whichever project it is in. A record is made with every component of its kind at once, the
//! one that names the project first ([`NewRecord`]). A component that only some records carry is
//! read from the record ([`ProjectGraph::component_of`]), and a component other than the one that
//! names the project is changed through the view that names it
//! ([`ProjectTransaction::edit_part`](super::ProjectTransaction::edit_part)).

use super::{InProject, InProjectView, ProjectGraph};
use crate::model::{Memory, MemoryView, MessageRouting, MessageRoutingView, Migrated, MigratedView, Project};
use ankurah::component::{Component, Components, Mutable, Projection, Views};
use ankurah::error::RetrievalError;
#[cfg(all(test, feature = "native"))]
use ankurah::{types::ComponentStructDescriptor, BaseComponent};
use ankurah::{Entity, Ref, View};
use ankurah_commons::cognition::{Intention, IntentionView};
use ankurah_commons::git::{Repository, RepositoryView};
use ankurah_commons::messaging::{Message, MessageView};
use ankurah_commons::records::{
    AcceptanceCriteria, AcceptanceCriteriaView, Created, CreatedView, Description, DescriptionView, Labels, LabelsView,
    Priority, PriorityView, Reason, ReasonView, Title, TitleView,
};
use ankurah_commons::text::{Quotation, QuotationView};

/// What a read of the graph hands out for one record: the view that names the record's project,
/// alone (`TaskView`) or beside the views of the record's other components
/// (`(PlacementView, IntentionParts)`). A record must carry every component the read names to be
/// found by it.
pub trait RecordViews: Views + Clone + Send + Sync + 'static {
    /// The view that names the record's project.
    type Own: InProjectView;
    /// The components these are the views of, which is what Ankurah's reads name.
    type Select: Projection<Views = Self>;

    /// The view that names the record's project.
    fn own(&self) -> &Self::Own;
}

impl<V: InProjectView> RecordViews for V {
    type Own = V;
    type Select = V::Model;

    fn own(&self) -> &V {
        self
    }
}

impl<V: InProjectView, R: Parts> RecordViews for (V, R) {
    type Own = V;
    type Select = (V::Model, R::Components);

    fn own(&self) -> &V {
        &self.0
    }
}

/// The views of a record's components other than the one that names its project: one component's
/// view (`RepositoryView`) or a tuple of them (`IntentionParts`). Each view that a read names, or a
/// creation makes ([`NewRecord`]), beside the one that names the project is listed once, below, and
/// none of them names a project, which the build holds of each. The graph adds the project to a
/// list's selection as a bare name, which Ankurah refuses where two of a read's components declare
/// it as different properties; and a creation asks the project of its first component alone, so
/// another that named one could name another project than the record is made in.
pub trait Parts: Views + Clone + Send + Sync + 'static {
    /// The components these are the views of.
    type Components: Projection<Views = Self>;
}

macro_rules! parts {
    ($($component:ty => $view:ty),* $(,)?) => {$(
        impl Parts for $view {
            type Components = $component;
        }
        const _: () = names_no_project!($view);
    )*

    /// The components listed here, as a store's catalog describes them, by which a test holds
    /// `durable::bind_all` to this list.
    #[cfg(all(test, feature = "native"))]
    pub(crate) fn components_of_parts() -> Vec<&'static ComponentStructDescriptor> {
        vec![$(<$component>::descriptor()),*]
    }
    };
}

/// Compiles for a view that names no project alone, so that the build refuses one that does where
/// [`parts!`] lists it: such a view has `check` by both implementations, and which is meant is then
/// not known.
macro_rules! names_no_project {
    ($view:ty) => {{
        trait NamesNoProject<By> {
            fn check() {}
        }
        struct ItsProject;
        impl<V> NamesNoProject<()> for V {}
        impl<V: InProjectView> NamesNoProject<ItsProject> for V {}
        let _ = <$view as NamesNoProject<_>>::check;
    }};
}

parts!(
    Intention => IntentionView,
    Title => TitleView,
    Description => DescriptionView,
    Reason => ReasonView,
    AcceptanceCriteria => AcceptanceCriteriaView,
    Priority => PriorityView,
    Labels => LabelsView,
    Created => CreatedView,
    Message => MessageView,
    MessageRouting => MessageRoutingView,
    Quotation => QuotationView,
    Repository => RepositoryView,
    Memory => MemoryView,
    Migrated => MigratedView,
);

/// A tuple of parts is the parts of one record that a read names. A read may name up to eleven, so
/// with the component that names the project it reads at most twelve of a record's; the record may
/// carry more.
macro_rules! parts_of_tuples {
    ($first:ident, $($rest:ident),+) => {
        impl<$first: Parts, $($rest: Parts),+> Parts for ($first, $($rest),+) {
            type Components = ($first::Components, $($rest::Components),+);
        }
        parts_of_tuples!($($rest),+);
    };
    ($last:ident) => {};
}
parts_of_tuples!(A, B, C, D, E, F, G, H, I, J, K);

/// What one creation makes: a component that names its project (`Relation`), or a flat tuple of a
/// record's components whose first does
/// ([`ProjectTransaction::create`](super::ProjectTransaction::create)). Ankurah makes one entity of
/// it, by one event that carries every component.
///
/// The views of the components after the first are [`Parts`], none of which names a project:
///
/// ```
/// use fwd_core::model::Placement;
/// use fwd_core::project_graph::ProjectTransaction;
/// # use ankurah_commons::records::Title;
/// # use fwd_core::project_graph::ProjectGraphError;
/// async fn titled(trx: &ProjectTransaction, title: Title) -> Result<(), ProjectGraphError> {
///     trx.create(&(Placement { project: trx.project() }, title)).await?;
///     Ok(())
/// }
/// ```
///
/// A tuple whose second component names a project too does not compile, since the record could name
/// another project there than the one it is made in:
///
/// ```compile_fail
/// use fwd_core::model::Placement;
/// use fwd_core::project_graph::ProjectTransaction;
/// # use fwd_core::project_graph::ProjectGraphError;
/// async fn twice(trx: &ProjectTransaction) -> Result<(), ProjectGraphError> {
///     trx.create(&(Placement { project: trx.project() }, Placement { project: trx.project() })).await?;
///     Ok(())
/// }
/// ```
///
/// Nor does one whose third component, or a later one, names a project:
///
/// ```compile_fail
/// use fwd_core::model::Placement;
/// use fwd_core::project_graph::ProjectTransaction;
/// # use ankurah_commons::records::Title;
/// # use fwd_core::project_graph::ProjectGraphError;
/// async fn again(trx: &ProjectTransaction, title: Title) -> Result<(), ProjectGraphError> {
///     trx.create(&(Placement { project: trx.project() }, title, Placement { project: trx.project() })).await?;
///     Ok(())
/// }
/// ```
///
/// It is `Clone` because a record of an owned project is given its components after its `Ownership`
/// (`ownership`), and Ankurah takes components added to a record by value.
pub trait NewRecord: Components + Clone {
    /// The component that names the record's project.
    type Own: InProject;

    /// The project the record names.
    fn project_ref(&self) -> Ref<Project>;

    /// The record that was made, as the transaction that made it has it.
    fn record(made: &Self::Mutables<'_>) -> Entity;
}

impl<C: InProject> NewRecord for C {
    type Own = C;

    fn project_ref(&self) -> Ref<Project> {
        InProject::project_ref(self)
    }

    fn record(made: &Self::Mutables<'_>) -> Entity {
        made.entity().read()
    }
}

/// A record is made of up to twelve components, as many as one creation of Ankurah's takes. The
/// project is asked of the first alone, so no other may name one.
macro_rules! new_records_of_tuples {
    ($first:ident $(, $rest:ident)*) => {
        impl<Own: InProject, $first: Component<View: Parts> + Clone $(, $rest: Component<View: Parts> + Clone)*> NewRecord
            for (Own, $first $(, $rest)*)
        {
            type Own = Own;

            fn project_ref(&self) -> Ref<Project> {
                InProject::project_ref(&self.0)
            }

            fn record(made: &Self::Mutables<'_>) -> Entity {
                made.0.entity().read()
            }
        }
        new_records_of_tuples!($($rest),*);
    };
    () => {};
}
new_records_of_tuples!(B, C, D, E, F, G, H, I, J, K, L);

impl ProjectGraph {
    /// The component `V` of the record `record` is a view of; none when the record does not carry
    /// it, as a record carries `Edited` only once edited and `Attribution` only when someone else
    /// wrote its words down.
    pub async fn component_of<V>(&self, record: &impl View) -> Result<Option<V>, RetrievalError>
    where
        V: View<Model: Component<View = V>>,
    {
        // A view of a component the node has not bound is refused before it looks at the record.
        self.ctx.resolve_model_id::<V::Model>().await?;
        match record.entity().cast::<V>(&self.ctx) {
            Ok(component) => Ok(Some(component)),
            Err(RetrievalError::MissingComponent { .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }
}
