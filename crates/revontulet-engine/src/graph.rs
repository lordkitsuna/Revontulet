//! Checks on a whole graph.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_api::internals;

/// Checks the size and length of every clip that `output` is made from. Must
/// pass before any frame renders.
///
/// # Errors
/// [`Error::InvalidArgument`] naming the filter with an impossible output.
pub fn validate(output: &Clip) -> Result<()> {
    let mut seen: Vec<&Clip> = vec![output];
    let mut next = 0;
    while let Some(&clip) = seen.get(next) {
        next += 1;
        if let Err(error) = clip.info().validate() {
            return Err(Error::InvalidArgument {
                filter: internals::name(clip),
                argument: "output",
                reason: error.to_string(),
            });
        }
        for input in internals::inputs(clip) {
            if !seen
                .iter()
                .any(|known| internals::is_same_node(known, input))
            {
                seen.push(input);
            }
        }
    }
    Ok(())
}
