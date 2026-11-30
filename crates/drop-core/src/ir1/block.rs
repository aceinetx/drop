use drop_util::table::*;

use crate::ir1::instruction::InstructionId;

pub type Block = Vec<InstructionId>;

pub type BlockTable = Table<Block>;
pub type BlockId = TableId<Block>;
