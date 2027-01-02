//! Native 0xf78b00 publication: copy a current row, otherwise clear to +0.
//! A previous scalar is only a warm input; it is not retained without a row.
use super::{Error, passes::ConstraintRow};

pub fn publish(rows: &[ConstraintRow], handle: Option<usize>) -> Result<f32, Error> {
    let value = match handle {
        Some(index) => rows.get(index).ok_or(Error::InvalidConstraint)?.impulse(),
        None => 0.,
    };
    if !value.is_finite() {
        return Err(Error::NonFiniteInput);
    }
    Ok(value)
}
