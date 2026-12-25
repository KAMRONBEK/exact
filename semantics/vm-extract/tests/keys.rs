//! A keyed operation must trap before it can consume a value or issue a send.
use exact_plan::Opcode;
use vm_extract::machine::{exec, Host, Instruction, Kind, Machine, Num, Trap, Val};

#[test]
fn keyed_operations_stop_at_the_instruction() {
    for op in [Opcode::SendKey, Opcode::PendingKey] {
        let ins = Instruction {
            pc: 3,
            op,
            args: [0; 3],
            number: 0.0,
        };
        let mut machine = Machine::new();
        machine.stack.push(Key);
        assert_eq!(
            exec(&mut Unused, &mut machine, ins),
            Err(Trap::MissingCapability {
                pc: 3,
                capability: "keyed parallel sends"
            })
        );
        assert_eq!(machine.stack.len(), 1);
    }
}

struct Unused;

macro_rules! unused {
    ($($name:ident($($args:tt)*) $(-> $result:ty)?;)*) => {
        $(fn $name($($args)*) $(-> $result)? { panic!(stringify!($name)) })*
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Key;

impl Val for Key {
    unused! {
        kind(&self) -> Kind<'_, Self>;
        number(_: f64) -> Self;
        index(_: usize) -> Self;
        boolean(_: bool) -> Self;
        unit() -> Self;
        none() -> Self;
        num(_: Num, _: f64, _: f64) -> Self;
        negate(_: f64) -> Self;
        num_eq(_: f64, _: f64) -> bool;
        str_eq(_: &Self, _: &Self) -> bool;
        concat(_: &Self, _: &Self) -> Option<Self>;
        str_cmp(_: Num, _: &Self, _: &Self) -> bool;
        count_scalars(&self) -> Self;
    }
}

impl Host<Key> for Unused {
    type Extent = ();
    unused! {
        fetch(&mut self, _: usize) -> Result<Option<(Instruction, usize)>, Trap>;
        code_len(&self) -> usize;
        string(&self, _: u64, _: usize) -> Result<Key, Trap>;
        load_slot(&self, _: u64, _: usize) -> Result<Key, Trap>;
        load_derive(&mut self, _: u64, _: usize) -> Result<Key, Trap>;
        load_resource(&mut self, _: u64, _: usize) -> Result<Key, Trap>;
        load_param(&self, _: u64, _: usize) -> Result<Key, Trap>;
        load_frame(&self, _: Opcode, _: u64, _: usize) -> Result<Key, Trap>;
        resource_flag(&self, _: Opcode, _: u64, _: usize) -> Result<bool, Trap>;
        resource_failure(&mut self, _: u64, _: usize) -> Result<Key, Trap>;
        mutation_failure(&mut self, _: u64, _: usize) -> Result<Key, Trap>;
        mutation_failed(&self, _: u64) -> bool;
        pending_mutation(&self, _: u64) -> bool;
        some(&mut self, _: Key, _: usize) -> Result<Key, Trap>;
        list(&mut self, _: Vec<Key>, _: usize) -> Result<Key, Trap>;
        record_len(&self, _: u64, _: usize) -> Result<usize, Trap>;
        record(&mut self, _: u64, _: Vec<Key>, _: usize) -> Result<Key, Trap>;
        native_props(&mut self, _: Vec<Key>, _: usize) -> Result<Key, Trap>;
        arity(&self, _: u64, _: usize) -> Result<usize, Trap>;
        call(&mut self, _: u64, _: &[Key], _: usize, _: usize) -> Result<Key, Trap>;
        may_write(&self, _: u64) -> bool;
        store(&mut self, _: u64, _: Key, _: usize) -> Result<(), Trap>;
        command(&mut self, _: u64, _: Vec<Key>);
        mutation_slot(&self, _: u64, _: usize) -> Result<u64, Trap>;
        send(&mut self, _: u64, _: u64, _: Vec<Key>);
        refresh(&mut self, _: u64);
        steps(&mut self, _: usize, _: usize) -> Result<(), Trap>;
        extent(&self) -> ();
        kept(&mut self, _: (), _: &Key, _: usize) -> Result<(), Trap>;
        collected(&mut self, _: Vec<Key>, _: ()) -> Key;
    }
}
