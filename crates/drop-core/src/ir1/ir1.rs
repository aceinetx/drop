use crate::ir1::block::*;
use crate::ir1::instruction::*;
use crate::parser::{BinopKind, Node, NodeFuncDef, NodeKind};
use std::collections::HashMap;
use std::mem;

type Scope = HashMap<String, InstructionId>;

#[derive(Debug)]
pub struct IR1 {
    pub ast: Vec<Node>,
    pub instructions: InstructionTable,
    pub scopes: Vec<Scope>,
    pub blocks: BlockTable,
    pub insert_block: BlockId,
}

impl IR1 {
    pub fn new(ast: Vec<Node>) -> Self {
        let mut inst = Self {
            ast,
            instructions: InstructionTable::new(),
            scopes: vec![HashMap::new()],
            blocks: BlockTable::new(),
            insert_block: BlockId::new(0),
        };
        inst.blocks.insert(Block::new());

        inst
    }

    fn insert_instruction(&mut self, inst: Instruction) -> InstructionId {
        let id = self.instructions.insert(inst);
        self.blocks[self.insert_block].push(id);

        id
    }

    fn lookup_variable(&self, name: &str) -> Option<InstructionId> {
        for scope in self.scopes.iter().rev() {
            if scope.contains_key(name) {
                return Some(scope[name]);
            }
        }
        None
    }

    fn generate_type(&mut self, ty: &NodeKind) -> Instruction {
        match ty {
            NodeKind::TypeRef(name) => Instruction::TypeRef(name.clone()),
            NodeKind::TypeConst(node) => {
                let inner = self.generate_type(&node.node);
                let id = self.insert_instruction(inner);
                Instruction::TypeConst(id)
            }
            NodeKind::TypePtr(node) => {
                let inner = self.generate_type(&node.node);
                let id = self.insert_instruction(inner);
                Instruction::TypePtr(id)
            }
            _ => panic!("generate_type accepted a non-type node"),
        }
    }

    fn generate_extern_funcdef(&mut self, funcdef: &NodeFuncDef) -> InstructionId {
        assert!(funcdef.is_extern);

        let mut args: Vec<FuncDefArg> = vec![];
        for arg in funcdef.args.iter() {
            let ty = self.generate_type(&arg.1.node);
            let ty_id = self.insert_instruction(ty);

            args.push(FuncDefArg {
                name: arg.0.clone(),
                ty: ty_id,
            });
        }

        let return_ty = self.generate_type(&funcdef.return_type.node);
        let return_ty_id = self.insert_instruction(return_ty);

        let inst = Instruction::FuncDef(FuncDef {
            is_extern: true,
            name: funcdef.name.clone(),
            args,
            body: None,
            return_type: return_ty_id,
        });

        let inst_id = self.insert_instruction(inst);

        self.scopes[0].insert(funcdef.name.clone(), inst_id);
        inst_id
    }

    fn generate_non_extern_funcdef(&mut self, funcdef: &NodeFuncDef) -> InstructionId {
        assert!(!funcdef.is_extern);

        let mut args: Vec<FuncDefArg> = vec![];
        for arg in funcdef.args.iter() {
            let ty = self.generate_type(&arg.1.node);
            let ty_id = self.insert_instruction(ty);

            args.push(FuncDefArg {
                name: arg.0.clone(),
                ty: ty_id,
            });
        }

        let return_ty = self.generate_type(&funcdef.return_type.node);
        let return_ty_id = self.insert_instruction(return_ty);

        let mut scope = Scope::new();
        for (i, arg) in args.iter().enumerate() {
            let alloca_inst = Instruction::Argument(i);
            let alloca_inst = self.insert_instruction(alloca_inst);

            scope.insert(arg.name.clone(), alloca_inst);
        }

        self.scopes.push(scope);
        let body = self
            .generate_generic_node(
                &funcdef
                    .body
                    .as_ref()
                    .expect("non extern function is expected to have a body")
                    .node,
            )
            .expect("generate_generic_node is expected to emit an instruction");
        self.scopes.pop();

        let inst = Instruction::FuncDef(FuncDef {
            is_extern: true,
            name: funcdef.name.clone(),
            args,
            body: Some(body),
            return_type: return_ty_id,
        });

        let inst_id = self.insert_instruction(inst);

        inst_id
    }

    fn generate_generic_node(&mut self, node: &NodeKind) -> Option<InstructionId> {
        match node {
            NodeKind::FunctionDef(funcdef) => {
                if !funcdef.is_extern
                /* we already generated declarations for these in Self::generate */
                {
                    Some(self.generate_non_extern_funcdef(&funcdef))
                } else {
                    None
                }
            }
            NodeKind::Block(vec) => {
                self.scopes.push(HashMap::new());

                let block_id = self.blocks.insert(Block::new());
                let prev_block_id = mem::replace(&mut self.insert_block, block_id);

                for x in vec.iter() {
                    self.generate_generic_node(&x.node).expect("generate_generic_node is expected to emit an instruction for every block node");
                }

                self.insert_block = prev_block_id;

                let inst = Instruction::Block(block_id);

                self.scopes.pop();

                Some(self.insert_instruction(inst))
            }
            NodeKind::Return(node) => {
                let inst = Instruction::Return(match node {
                    Some(node) => self.generate_generic_node(&node.node),
                    None => None,
                });

                Some(self.insert_instruction(inst))
            }
            NodeKind::VarRef(name) => {
                let alloca_inst = self.lookup_variable(name).expect(&format!(
                    "TODO: real error messages for undeclared variables {}",
                    name
                ));

                let inst = Instruction::Load(alloca_inst);
                let inst_id = self.insert_instruction(inst);

                Some(inst_id)
            }
            NodeKind::Call(function_value, node_args) => {
                let function_ref = self.generate_generic_node(&function_value.node).unwrap();

                let mut args: Vec<InstructionId> = vec![];
                for arg in node_args.iter() {
                    args.push(self.generate_generic_node(&arg.node).unwrap());
                }

                let inst = Instruction::Call(function_ref, args);

                Some(self.insert_instruction(inst))
            }
            NodeKind::String(s) => Some(self.insert_instruction(Instruction::String(s.clone()))),
            NodeKind::Number(n) => Some(self.insert_instruction(Instruction::Number(*n))),
            NodeKind::Binop(lhs, op, rhs) => {
                let lhs_id = self.generate_generic_node(&lhs.node).unwrap();
                let rhs_id = self.generate_generic_node(&rhs.node).unwrap();

                let inst = match op {
                    BinopKind::Add => Instruction::Add(lhs_id, rhs_id),
                    BinopKind::Sub => Instruction::Sub(lhs_id, rhs_id),
                    BinopKind::Mul => Instruction::Mul(lhs_id, rhs_id),
                    BinopKind::Div => Instruction::Div(lhs_id, rhs_id),
                };

                Some(self.insert_instruction(inst))
            }
            other => todo!("{:#?}", other),
        }
    }

    pub fn generate(&mut self) {
        let ast = std::mem::take(&mut self.ast);

        // generate declarations before definitions
        for node in ast.iter() {
            match &node.node {
                NodeKind::FunctionDef(funcdef) => {
                    if funcdef.is_extern {
                        self.generate_extern_funcdef(funcdef);
                    }
                }
                _ => (),
            }
        }

        // eprintln!("==================== INSTRUCTIONS ==================== ");
        // eprintln!("{:#?}", self.instructions);
        // eprintln!("==================== SCOPES ==================== ");
        // eprintln!("{:#?}", self.scopes);

        for node in ast.iter() {
            self.generate_generic_node(&node.node);
        }

        // eprintln!("==================== INSTRUCTIONS ==================== ");
        // eprintln!("{:#?}", self.instructions);

        self.ast = ast;
    }
}

pub fn ir1_gen(root: Node) -> IR1 {
    let NodeKind::Root(ast) = root.node else {
        panic!()
    };

    let mut ir1 = IR1::new(ast);
    ir1.generate();

    ir1
}
