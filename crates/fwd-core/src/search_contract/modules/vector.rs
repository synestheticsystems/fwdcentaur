//! A vector: the numbers a model gave for a text, checked and brought to length one.

/// Numbers of length one, so that how alike two texts are is the dot product of their vectors: 1 for
/// two that point the same way, 0 for two that have nothing in common.
#[derive(Debug, Clone, PartialEq)]
pub struct Vector(Vec<f32>);

/// A list of numbers holds one that is infinite or no number at all, so nothing can be compared with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a value among the numbers is infinite or no number")]
pub struct NotFinite;

impl Vector {
    /// The vector that points where `numbers` do, and none when they are all nothing, which point
    /// nowhere.
    pub fn of(numbers: Vec<f32>) -> Result<Option<Vector>, NotFinite> {
        if numbers.iter().any(|number| !number.is_finite()) {
            return Err(NotFinite);
        }
        // Summed as 64-bit numbers, in which no square of a 32-bit one is lost or runs over.
        let length = numbers.iter().map(|number| f64::from(*number).powi(2)).sum::<f64>().sqrt();
        if length == 0.0 {
            return Ok(None);
        }
        Ok(Some(Vector(numbers.into_iter().map(|number| (f64::from(number) / length) as f32).collect())))
    }

    pub fn numbers(&self) -> &[f32] {
        &self.0
    }

    /// How alike this vector and `other` are. It means something only for two that one model made.
    pub fn likeness(&self, other: &Vector) -> f32 {
        self.0.iter().zip(&other.0).map(|(a, b)| a * b).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vector_has_length_one_and_numbers_that_are_all_nothing_give_none() {
        let vector = |numbers: &[f32]| Vector::of(numbers.to_vec());
        assert_eq!(vector(&[3.0, 4.0]), Ok(Some(Vector(vec![0.6, 0.8]))));
        // Numbers whose squares no 32-bit number holds.
        for large_or_small in [3e30, 3e-30] {
            let one_way = vector(&[large_or_small, large_or_small]).unwrap().unwrap();
            assert!((one_way.likeness(&one_way) - 1.0).abs() < 1e-6, "{one_way:?}");
        }
        assert_eq!(vector(&[0.0, -0.0]), Ok(None));
        assert_eq!(vector(&[1.0, f32::NAN]), Err(NotFinite));
        assert_eq!(vector(&[f32::INFINITY, 0.0]), Err(NotFinite));
    }
}
