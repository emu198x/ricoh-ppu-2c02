# ricoh-ppu-2c02

The Ricoh 2C02, the NES and Famicom picture processing unit, as a Rust crate
you can use on its own.

| Crate | Registry |
|---|---|
| [`emu198x-ricoh-ppu-2c02`](https://github.com/emu198x/ricoh-ppu-2c02/tree/main/crates/emu198x-ricoh-ppu-2c02) | [crates.io](https://crates.io/crates/emu198x-ricoh-ppu-2c02) |

Part of [Emu198x](https://emu198x.github.io/), a family of cycle-accurate
retro-computing emulators. The NES machine uses it.

## What it models

The PPU is stepped one dot at a time. A frame is 341 dots by 262 scanlines on
NTSC.

- **Background:** the tile pipeline and the loopy scroll registers.
- **Sprites:** evaluation, including the hardware overflow bug, and the
  sprite fetches.
- **Timing:** NMI with its two-dot pipeline delay, the vertical-blank flag, the
  odd-frame dot skip, and the PAL 2C07's timing as a region setting.
- **Registers:** the CPU-facing register port at `$2000`-`$2007`, with open-bus
  decay and the write lockout after reset.
- **Output:** a 256 by 240 framebuffer in ARGB, using the standard NTSC
  palette, with greyscale and colour emphasis.

The machine drives the register port and routes the public `nmi` field to the
CPU between ticks. The PPU reaches the cartridge through `PpuCartridge`, a
trait this crate owns: CHR reads and writes, the nametable `Mirroring` mode,
nametable overrides, and the A12 edges that MMC3's IRQ counter counts. Any
cartridge model can implement it.

The region is set with `Ppu::new_with_timing` (pre-render line 261 for NTSC,
311 for PAL, and the master-clock divider) and `set_odd_frame_dot_skip`. The
crate models no finer difference between 2C02 and 2C07 parts, and I have not
checked whether any revision behaves differently.

## Using it

```rust
use emu198x_ricoh_ppu_2c02::{FB_HEIGHT, FB_WIDTH, Mirroring, Ppu, PpuCartridge};

/// A cartridge with 8 KiB of CHR RAM and horizontal mirroring.
struct Cart {
    chr: [u8; 0x2000],
}

impl PpuCartridge for Cart {
    fn chr_read(&mut self, addr: u16) -> u8 {
        self.chr[usize::from(addr & 0x1FFF)]
    }

    fn chr_write(&mut self, addr: u16, value: u8) {
        self.chr[usize::from(addr & 0x1FFF)] = value;
    }

    fn mirroring(&self) -> Mirroring {
        Mirroring::Horizontal
    }
}

let mut cart = Cart { chr: [0; 0x2000] };
let mut ppu = Ppu::new();
ppu.cpu_write(0x2001, 0x1E, &mut cart); // show background and sprites

// One frame: 341 dots by 262 scanlines.
for _ in 0..341 * 262 {
    ppu.tick(&mut cart);
}
assert_eq!(ppu.framebuffer().len(), (FB_WIDTH * FB_HEIGHT) as usize);
```

The [API documentation](https://docs.rs/emu198x-ricoh-ppu-2c02) is on docs.rs.

## How it is checked

The tests are unit tests in
[`src/lib.rs`](https://github.com/emu198x/ricoh-ppu-2c02/blob/main/crates/emu198x-ricoh-ppu-2c02/src/lib.rs). The table lists the sources that the source
comments name. "Mesen" means behaviour compared with that emulator, which is
an implementation, not a measurement of hardware. I could not find the blargg
test ROMs run in this repository; the comments cite them as the origin of
the behaviour, and a comment on `FRAME_ROUTING_VERSION` says pulling them into
CI was planned.

| Area | Checked against |
|---|---|
| Vertical-blank flag and NMI timing, even/odd frame timing | blargg's `ppu_vbl_nmi` tests, including `10-even_odd_timing`, and Mesen, per the source comments |
| Sprite evaluation, including the overflow bug | Mesen's `ProcessSpriteEvaluation`, per the source comment; unit tests for the real and false overflow cases |
| Open-bus behaviour and decay | blargg's `ppu_open_bus`, and the NESdev wiki table, per the source comments |
| Double `$2007` read | blargg's `double_2007_read`, per the source comment |
| OAM attribute bits | NESdev wiki and blargg's `oam_stress`, per the test comment |
| Write lockout after reset | NESdev wiki "PPU power up state" and Mesen, per the source comment |
| Scroll register copies and increments, mirroring modes, palette | Unit tests of the crate; no external source named |

No test here compares the crate with a recording from a real NES.

## Known accuracy bugs

Every Emu198x chip shares one issue tracker, in the
[emulator's repository](https://github.com/emu198x/emu198x/issues?q=is%3Aissue%20is%3Aopen%20label%3Achip%3Aricoh-ppu-2c02),
where this chip's issues carry the `chip:ricoh-ppu-2c02` label. This list was
last checked against it on 10 December 2026.

- **Four-screen nametables panic.** The PPU holds only the console's 2 KiB of
  nametable RAM. A four-screen cartridge reaches beyond it, so accepted
  four-screen NROM images panic at the third page. The issue records the
  reproduction and a proposed fix that gives the cartridge its own nametable
  RAM, awaiting approval. The source documents the same limit on
  `read_nametable_mirrored`.
  ([emu198x#92](https://github.com/emu198x/emu198x/issues/92))

## Uncertainties

These are places where I don't know that the crate is right.

- **The open-bus decay time.** The source takes about 600 ms as typical, "per
  nesdev", and says real hardware varies with the chip and its temperature.
  The constant is rounded down to stay below the one-second probe in blargg's
  `ppu_open_bus` test 3
  ([`src/lib.rs`](https://github.com/emu198x/ricoh-ppu-2c02/blob/main/crates/emu198x-ricoh-ppu-2c02/src/lib.rs), near line 288).
- **The power-on palette.** Real palette RAM powers up indeterminate. The
  crate uses the table that blargg's `power_up_palette` test expects, which
  Mesen and FCEUX also use
  ([`src/lib.rs`](https://github.com/emu198x/ricoh-ppu-2c02/blob/main/crates/emu198x-ricoh-ppu-2c02/src/lib.rs), near line 336).
- **PAL in a whole machine.** The crate takes PAL timing as a setting. The open
  issue [emu198x#80](https://github.com/emu198x/emu198x/issues/80) says the NES
  machine hardwires NTSC. I have not checked whether that is still so.

## Not modelled

- **Cartridge-owned nametable memory.** The crate holds the console's 2 KiB
  only. Four-screen memory and mapper-supplied nametables belong to the
  cartridge, through `PpuCartridge`
  ([`src/cartridge.rs`](https://github.com/emu198x/ricoh-ppu-2c02/blob/main/crates/emu198x-ricoh-ppu-2c02/src/cartridge.rs), the `FourScreen` variant).

## Reporting a difference from real hardware

Open an issue on
[emu198x/emu198x](https://github.com/emu198x/emu198x/issues/new/choose),
whether you use this crate on its own or inside the emulator. This
repository takes pull requests but not issues, so that every report is in
one place and nobody has to know which chip is at fault before filing.

The most useful reports name the console model and revision, include the
program or register sequence, and say what real hardware does and how you
know: a wiki page, a recording, or a test from a suite such as blargg's.

## Contributing

See the [contributing guide](https://github.com/emu198x/.github/blob/main/CONTRIBUTING.md).
A fix should cite the hardware source it follows and come with a test that
fails without it.

## Releases and licence

The crate is versioned on its own and bumps only when it changes; see the
[changelog](https://github.com/emu198x/ricoh-ppu-2c02/blob/main/crates/emu198x-ricoh-ppu-2c02/CHANGELOG.md). Releases go
through release-plz: merging its release pull request tags the crate and
publishes it.

Licensed GPL-2.0-or-later.
