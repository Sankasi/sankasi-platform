//! BL4690: Industry clouds — Financial Services (row 167) and Nonprofit (row 175).
//!
//! Financial Services Cloud equivalent: client profiles with household groups
//! and financial goals tracked against target amounts. Nonprofit Cloud
//! equivalent: donations, grants and programmes with allocation of funds.

pub mod bl4690_financial_services;
pub mod bl4690_nonprofit;
pub mod bl4698_industries;

pub use bl4690_financial_services::*;
pub use bl4690_nonprofit::*;
pub use bl4698_industries::*;

pub mod bl4671_industries;

pub use bl4671_industries::*;
