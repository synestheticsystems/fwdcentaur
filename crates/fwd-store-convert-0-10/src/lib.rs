//! Carries a fwd data folder whose store Ankurah c8df01cc wrote to the stored format of Ankurah 0.10.
//! See README.md.

pub mod carry;
pub mod folder;
pub mod fwd;
pub mod judge;
pub mod old_build;
pub mod program;
pub mod report;
pub mod run;
pub mod stop;

#[cfg(test)]
mod converted;
#[cfg(test)]
mod fixture;
#[cfg(test)]
mod stand_in;
