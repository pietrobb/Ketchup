//! Which parts a cutting plan lays on stock, and which way. A piece that fitted no
//! stock is not put right where no `stock()` is declared for it any more, or
//! nothing holds it one way round on the sheet (review run 1999).

use super::{Looked, Why};
use crate::cutting::{Stock, StockKind};
use crate::model::{Part, ProgramModel};
use std::collections::BTreeMap;
use std::fmt;

/// Why no cutting plan lays out a part.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum NotCut {
    NoStock(String),
    NoMaterial,
    NotMade,
}

impl fmt::Display for NotCut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoStock(material) => write!(f, "no stock() is declared for {material:?}"),
            Self::NoMaterial => write!(f, "the part has no material"),
            Self::NotMade => write!(f, "the part is bought or left out of production()"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Cut {
    No(NotCut),
    Yes {
        /// Whether it is laid on a sheet either way round.
        turns: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Cuts(BTreeMap<String, Cut>);

fn turns(part: &Part, stock: &Stock) -> bool {
    let axis = (stock.along.as_ref()).and_then(|along| part.attributes.get(along));
    stock.kind == StockKind::Sheets
        && !axis.is_some_and(|axis| ["x", "y", "z", "X", "Y", "Z"].contains(&axis.as_str()))
}

impl Cuts {
    pub(super) fn of(model: &ProgramModel) -> Self {
        let cut = |part: &Part| {
            if !part.made() || !model.in_production(part) {
                return Cut::No(NotCut::NotMade);
            }
            let Some(material) = &part.material else {
                return Cut::No(NotCut::NoMaterial);
            };
            match model.stock.get(material) {
                Some(stock) => Cut::Yes {
                    turns: turns(part, stock),
                },
                None => Cut::No(NotCut::NoStock(material.clone())),
            }
        };
        Self(
            (model.parts.iter())
                .map(|part| (part.name.clone(), cut(part)))
                .collect(),
        )
    }

    /// The same with the parts called as `now` calls them.
    pub(super) fn called(&self, now: impl Fn(&str) -> String) -> Self {
        Self((self.0.iter().map(|(name, cut)| (now(name), cut.clone()))).collect())
    }

    /// Whether `part`, which no stock held `there`, was laid on stock here, and as
    /// strictly.
    pub(super) fn looked(&self, there: &Self, part: &str, later: bool) -> Looked {
        match (self.0.get(part), there.0.get(part)) {
            (Some(Cut::No(why)), _) => Looked::No(Why::NotCut(why.clone())),
            // An edit that asks for more brings what then fails.
            (Some(Cut::Yes { turns: true }), Some(Cut::Yes { turns: false })) if later => {
                Looked::No(Why::Turns(part.to_owned()))
            }
            _ => Looked::Yes,
        }
    }
}
