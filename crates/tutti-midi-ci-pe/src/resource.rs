//! The standard Resources, one module for each family: their Property Data types, the
//! JSON each reads and writes, and the one [`Resource`](spec::Resource) row of each.

pub(crate) mod channels;
pub(crate) mod controllers;
pub(crate) mod device_info;
pub(crate) mod links;
pub(crate) mod list;
pub(crate) mod programs;
pub(crate) mod resource_list;
pub(crate) mod simple;
pub(crate) mod spec;
pub(crate) mod state;
