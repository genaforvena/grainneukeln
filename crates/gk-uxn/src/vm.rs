//! A pure-Rust Uxn VM, enough to run `uxn_ctrl/paramgen.rom` the way the vendored `uxncli` does:
//! argv tokens are fed to the console device as newline-terminated lines, the ROM answers through its
//! console vector, and whatever it writes to the console output port is the result.
//!
//! Semantics follow the Uxn specification: 64 KiB RAM, two 256-byte stacks with 8-bit pointers, an
//! opcode byte whose bit 5 selects short (16-bit) mode, bit 6 return mode and bit 7 keep mode.
//! A 16-bit value is pushed high byte first, so its low byte is on top.

const RAM_SIZE: usize = 0x1_0000;
const PROGRAM_START: u16 = 0x0100;

/// Console device ports (device 0x10).
const CONSOLE_VECTOR: usize = 0x10;
const CONSOLE_READ: usize = 0x12;
const CONSOLE_WRITE: u8 = 0x18;
/// System device port: a write here stops the machine (the ROM's `#01 #0f DEO` halt).
const SYSTEM_STATE: u8 = 0x0f;

#[derive(Debug, PartialEq, Eq)]
pub enum VmError {
    /// The ROM does not fit above the program start address.
    RomTooLarge(usize),
    /// The machine did not return to the top level within the step budget.
    StepBudgetExceeded,
}

#[derive(Clone)]
struct Stack {
    dat: [u8; 256],
    ptr: u8,
}

impl Stack {
    fn new() -> Self {
        Stack {
            dat: [0; 256],
            ptr: 0,
        }
    }

    fn push8(&mut self, v: u8) {
        self.dat[self.ptr as usize] = v;
        self.ptr = self.ptr.wrapping_add(1);
    }
}

pub struct Uxn {
    ram: Vec<u8>,
    wst: Stack,
    rst: Stack,
    pc: u16,
    dev: [u8; 256],
    /// Bytes the ROM wrote to the console output port.
    pub output: Vec<u8>,
    halted: bool,
}

/// How one run of the machine ended.
enum Flow {
    /// `BRK`: return to the caller of the vector.
    Break,
    /// A write to the system port: the machine is done.
    Halt,
}

impl Uxn {
    /// Load a ROM at 0x0100 and run it from its start until it executes `BRK` (as `uxncli` does).
    pub fn boot(rom: &[u8]) -> Result<Uxn, VmError> {
        let max = RAM_SIZE - PROGRAM_START as usize;
        if rom.len() > max {
            return Err(VmError::RomTooLarge(rom.len()));
        }
        let mut uxn = Uxn {
            ram: vec![0; RAM_SIZE],
            wst: Stack::new(),
            rst: Stack::new(),
            pc: PROGRAM_START,
            dev: [0; 256],
            output: Vec::new(),
            halted: false,
        };
        uxn.ram[PROGRAM_START as usize..PROGRAM_START as usize + rom.len()].copy_from_slice(rom);
        uxn.run_from(PROGRAM_START)?;
        Ok(uxn)
    }

    /// Feed each byte to the console: store it at the read port and call the console vector.
    /// Bytes that arrive after the machine halted are dropped, as `uxncli` stops reading.
    pub fn feed_console(&mut self, bytes: &[u8]) -> Result<(), VmError> {
        for &b in bytes {
            if self.halted {
                break;
            }
            self.dev[CONSOLE_READ] = b;
            let vector =
                u16::from_be_bytes([self.dev[CONSOLE_VECTOR], self.dev[CONSOLE_VECTOR + 1]]);
            if vector != 0 {
                self.run_from(vector)?;
            }
        }
        Ok(())
    }

    /// Whether the ROM wrote to the system port.
    pub fn halted(&self) -> bool {
        self.halted
    }

    fn run_from(&mut self, start: u16) -> Result<(), VmError> {
        // Generous bound: the paramgen ROM runs a few hundred opcodes per line.
        const BUDGET: u32 = 1_000_000;
        self.pc = start;
        for _ in 0..BUDGET {
            if self.halted {
                return Ok(());
            }
            let opc = self.fetch();
            match self.exec(opc) {
                Some(Flow::Break) => return Ok(()),
                Some(Flow::Halt) => {
                    self.halted = true;
                    return Ok(());
                }
                None => {}
            }
        }
        Err(VmError::StepBudgetExceeded)
    }

    fn fetch(&mut self) -> u8 {
        let b = self.ram[self.pc as usize];
        self.pc = self.pc.wrapping_add(1);
        b
    }

    fn read16_at(&self, addr: u16) -> u16 {
        u16::from_be_bytes([
            self.ram[addr as usize],
            self.ram[addr.wrapping_add(1) as usize],
        ])
    }

    fn stack(&self, r: bool) -> &Stack {
        if r {
            &self.rst
        } else {
            &self.wst
        }
    }

    fn stack_mut(&mut self, r: bool) -> &mut Stack {
        if r {
            &mut self.rst
        } else {
            &mut self.wst
        }
    }

    /// Pop one value (8 or 16 bits) from stack `r`, moving the cursor `pos` down. The caller decides
    /// whether the pointer moves (it does not in keep mode).
    fn pop(&self, r: bool, pos: &mut u8, short: bool) -> u16 {
        let st = self.stack(r);
        *pos = pos.wrapping_sub(1);
        let lo = st.dat[*pos as usize];
        if short {
            *pos = pos.wrapping_sub(1);
            let hi = st.dat[*pos as usize];
            u16::from_be_bytes([hi, lo])
        } else {
            lo as u16
        }
    }

    fn push(&mut self, r: bool, v: u16, short: bool) {
        let st = self.stack_mut(r);
        if short {
            st.push8((v >> 8) as u8);
            st.push8(v as u8);
        } else {
            st.push8(v as u8);
        }
    }

    /// Start an operation on stack `r`: the cursor begins at the stack pointer.
    fn begin(&self, r: bool) -> u8 {
        self.stack(r).ptr
    }

    /// End an operation: in keep mode the pointer is left alone, otherwise it moves to the cursor.
    fn end(&mut self, r: bool, keep: bool, pos: u8) {
        if !keep {
            self.stack_mut(r).ptr = pos;
        }
    }

    /// Relative jump target: `pc` plus the signed 8-bit offset.
    fn rel8(&self, offset: u8) -> u16 {
        self.pc.wrapping_add(offset as i8 as i16 as u16)
    }

    fn deo(&mut self, port: u8, v: u8) -> Option<Flow> {
        self.dev[port as usize] = v;
        match port {
            CONSOLE_WRITE => self.output.push(v),
            SYSTEM_STATE => return Some(Flow::Halt),
            _ => {}
        }
        None
    }

    fn dei(&self, port: u8) -> u8 {
        self.dev[port as usize]
    }

    /// Execute one opcode. `Some` when the run ends (BRK or a halt write).
    fn exec(&mut self, opc: u8) -> Option<Flow> {
        let short = opc & 0x20 != 0;
        let r = opc & 0x40 != 0;
        let keep = opc & 0x80 != 0;
        let base = opc & 0x1f;

        if base == 0 {
            return self.exec_immediate(opc);
        }

        let mut pos = self.begin(r);
        match base {
            0x01 => {
                // INC
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.push(r, a.wrapping_add(1), short);
            }
            0x02 => {
                // POP
                self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
            }
            0x03 => {
                // NIP: a b -> b
                let b = self.pop(r, &mut pos, short);
                self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.push(r, b, short);
            }
            0x04 => {
                // SWP: a b -> b a
                let b = self.pop(r, &mut pos, short);
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.push(r, b, short);
                self.push(r, a, short);
            }
            0x05 => {
                // ROT: a b c -> b c a
                let c = self.pop(r, &mut pos, short);
                let b = self.pop(r, &mut pos, short);
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.push(r, b, short);
                self.push(r, c, short);
                self.push(r, a, short);
            }
            0x06 => {
                // DUP: a -> a a
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.push(r, a, short);
                self.push(r, a, short);
            }
            0x07 => {
                // OVR: a b -> a b a
                let b = self.pop(r, &mut pos, short);
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.push(r, a, short);
                self.push(r, b, short);
                self.push(r, a, short);
            }
            0x08..=0x0b => {
                // EQU NEQ GTH LTH: compare two values, the result is one byte.
                let b = self.pop(r, &mut pos, short);
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                let res = match base {
                    0x08 => a == b,
                    0x09 => a != b,
                    0x0a => a > b,
                    _ => a < b,
                };
                self.push(r, res as u16, false);
            }
            0x0c => {
                // JMP: dst on top; short is absolute, otherwise relative to pc.
                let dst = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.jump(dst, short);
            }
            0x0d => {
                // JCN: dst on top, condition byte below it.
                let dst = self.pop(r, &mut pos, short);
                let cond = self.pop(r, &mut pos, false);
                self.end(r, keep, pos);
                if cond != 0 {
                    self.jump(dst, short);
                }
            }
            0x0e => {
                // JSR: the return address goes to the other stack, 16 bits.
                let dst = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                let ret = self.pc;
                self.push(!r, ret, true);
                self.jump(dst, short);
            }
            0x0f => {
                // STH: move a value to the other stack.
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.push(!r, a, short);
            }
            0x10 => {
                // LDZ: load from the zero page.
                let addr = self.pop(r, &mut pos, false) as u8;
                self.end(r, keep, pos);
                let v = if short {
                    u16::from_be_bytes([
                        self.ram[addr as usize],
                        self.ram[addr.wrapping_add(1) as usize],
                    ])
                } else {
                    self.ram[addr as usize] as u16
                };
                self.push(r, v, short);
            }
            0x11 => {
                // STZ: address on top, value below.
                let addr = self.pop(r, &mut pos, false) as u8;
                let v = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.store(addr as u16, v, short, true);
            }
            0x12 => {
                // LDR: load relative to pc.
                let off = self.pop(r, &mut pos, false) as u8;
                self.end(r, keep, pos);
                let addr = self.rel8(off);
                let v = if short {
                    self.read16_at(addr)
                } else {
                    self.ram[addr as usize] as u16
                };
                self.push(r, v, short);
            }
            0x13 => {
                // STR: address relative to pc, value below.
                let off = self.pop(r, &mut pos, false) as u8;
                let v = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                let addr = self.rel8(off);
                self.store(addr, v, short, false);
            }
            0x14 => {
                // LDA: 16-bit absolute address.
                let addr = self.pop(r, &mut pos, true);
                self.end(r, keep, pos);
                let v = if short {
                    self.read16_at(addr)
                } else {
                    self.ram[addr as usize] as u16
                };
                self.push(r, v, short);
            }
            0x15 => {
                // STA: 16-bit address on top, value below.
                let addr = self.pop(r, &mut pos, true);
                let v = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.store(addr, v, short, false);
            }
            0x16 => {
                // DEI: read a device port (short reads port and port+1).
                let port = self.pop(r, &mut pos, false) as u8;
                self.end(r, keep, pos);
                let v = if short {
                    u16::from_be_bytes([self.dei(port), self.dei(port.wrapping_add(1))])
                } else {
                    self.dei(port) as u16
                };
                self.push(r, v, short);
            }
            0x17 => {
                // DEO: port on top, value below. Short writes the high byte to port, low to port+1.
                let port = self.pop(r, &mut pos, false) as u8;
                let v = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                if short {
                    if let Some(f) = self.deo(port, (v >> 8) as u8) {
                        return Some(f);
                    }
                    return self.deo(port.wrapping_add(1), v as u8);
                }
                return self.deo(port, v as u8);
            }
            0x18..=0x1d => {
                // ADD SUB MUL DIV AND ORA EOR (base 0x18..0x1e below): b on top, a below.
                let b = self.pop(r, &mut pos, short);
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                let v = match base {
                    0x18 => a.wrapping_add(b),
                    0x19 => a.wrapping_sub(b),
                    0x1a => a.wrapping_mul(b),
                    // Division by zero yields 0, as the reference VM does.
                    0x1b => a.checked_div(b).unwrap_or(0),
                    0x1c => a & b,
                    _ => a | b,
                };
                self.push(r, v, short);
            }
            0x1e => {
                // EOR
                let b = self.pop(r, &mut pos, short);
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                self.push(r, a ^ b, short);
            }
            0x1f => {
                // SFT: the shift byte is on top, the value below. Low nibble shifts right, high left.
                let shift = self.pop(r, &mut pos, false) as u8;
                let a = self.pop(r, &mut pos, short);
                self.end(r, keep, pos);
                let right = (shift & 0x0f) as u32;
                let left = (shift >> 4) as u32;
                let v = (a >> right) << left;
                self.push(r, v, short);
            }
            _ => unreachable!("base opcode {base:#04x} is covered above"),
        }
        None
    }

    /// Opcodes whose low five bits are zero: BRK, the immediate jumps and the literals.
    fn exec_immediate(&mut self, opc: u8) -> Option<Flow> {
        if opc == 0x00 {
            return Some(Flow::Break);
        }
        if opc & 0x80 != 0 {
            // LIT: the literal is the next byte, or next two when short; r selects the return stack.
            let short = opc & 0x20 != 0;
            let r = opc & 0x40 != 0;
            let v = if short {
                let v = self.read16_at(self.pc);
                self.pc = self.pc.wrapping_add(2);
                v
            } else {
                let v = self.ram[self.pc as usize] as u16;
                self.pc = self.pc.wrapping_add(1);
                v
            };
            self.push(r, v, short);
            return None;
        }
        // JCI (0x20), JMI (0x40), JSI (0x60): a 16-bit offset after the opcode, relative to the byte after it.
        let off = self.read16_at(self.pc);
        self.pc = self.pc.wrapping_add(2);
        match opc {
            0x20 => {
                // JCI: pops the condition byte from the working stack.
                let mut pos = self.begin(false);
                let cond = self.pop(false, &mut pos, false);
                self.end(false, false, pos);
                if cond != 0 {
                    self.pc = self.pc.wrapping_add(off);
                }
            }
            0x40 => self.pc = self.pc.wrapping_add(off),
            0x60 => {
                let ret = self.pc;
                self.push(true, ret, true);
                self.pc = self.pc.wrapping_add(off);
            }
            _ => {}
        }
        None
    }

    /// Jump to `dst`: absolute when short, else relative to the current pc (signed 8-bit).
    fn jump(&mut self, dst: u16, short: bool) {
        if short {
            self.pc = dst;
        } else {
            self.pc = self.pc.wrapping_add(dst as u8 as i8 as i16 as u16);
        }
    }

    fn store(&mut self, addr: u16, v: u16, short: bool, zero_page: bool) {
        let wrap = |a: u16| if zero_page { a & 0x00ff } else { a };
        if short {
            self.ram[addr as usize] = (v >> 8) as u8;
            self.ram[wrap(addr.wrapping_add(1)) as usize] = v as u8;
        } else {
            self.ram[addr as usize] = v as u8;
        }
    }
}

/// Run `paramgen`-style ROM the way `uxncli ROM ARG...` does: each argument is fed to the console as
/// a newline-terminated line, in order. Returns what the ROM printed.
pub fn run_with_args(rom: &[u8], args: &[&str]) -> Result<Vec<u8>, VmError> {
    let mut uxn = Uxn::boot(rom)?;
    let mut input = Vec::new();
    for a in args {
        input.extend_from_slice(a.as_bytes());
        input.push(b'\n');
    }
    uxn.feed_console(&input)?;
    Ok(uxn.output)
}
