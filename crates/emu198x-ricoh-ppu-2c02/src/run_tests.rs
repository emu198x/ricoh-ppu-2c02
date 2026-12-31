//! [`Ppu::run`] draws a tile at a time where it can. These race it against
//! single dots, with random register traffic part-way along lines, and a
//! cartridge that notes everything the PPU tells it and when.

use super::*;

/// What the cartridge saw, in order.
#[derive(Clone, Debug, PartialEq)]
enum Seen {
    A12(bool, u64),
    Bus(u16, bool),
    Pattern(u16, PatternFetch),
}

struct Board {
    chr: Vec<u8>,
    seen: Vec<Seen>,
    mirroring: Mirroring,
}

impl PpuCartridge for Board {
    fn chr_read(&mut self, addr: u16) -> u8 {
        self.chr[usize::from(addr & 0x1FFF)]
    }

    fn chr_read_rendering(&mut self, addr: u16, fetch: PatternFetch) -> u8 {
        self.seen.push(Seen::Pattern(addr, fetch));
        let value = self.chr_read(addr);
        // Like an MMC2: a fetch changes what later ones find.
        if addr & 0x0FF8 == 0x0FD8 {
            self.chr.rotate_left(16);
        }
        value
    }

    fn chr_write(&mut self, addr: u16, value: u8) {
        self.chr[usize::from(addr & 0x1FFF)] = value;
    }

    fn mirroring(&self) -> Mirroring {
        self.mirroring
    }

    fn notify_a12_rendering(&mut self, high: bool, clock: u64) {
        self.seen.push(Seen::A12(high, clock));
    }

    fn notify_ppu_read(&mut self, addr: u16, rendering: bool) {
        self.seen.push(Seen::Bus(addr, rendering));
    }
}

#[test]
fn a_run_matches_single_dots() {
    let (mut vblanks, mut hits, mut overflows) = (0, 0, 0);
    for seed in 1..=24_u32 {
        let pal = seed % 4 == 0;
        let mut ahead = if pal {
            Ppu::new_with_timing(311, 5)
        } else {
            Ppu::new_with_timing(261, 4)
        };
        ahead.set_odd_frame_dot_skip(!pal);
        if seed % 8 == 0 {
            ahead.set_vblank_line(291);
        }
        let mut stepped = ahead.clone();
        let mut state = seed.wrapping_mul(0x9E37_79B9) | 1;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let mirroring = if seed % 2 == 0 {
            Mirroring::Vertical
        } else {
            Mirroring::SingleScreenUpper
        };
        let boards = [(); 2].map(|()| Vec::new());
        let chr: Vec<u8> = (0..0x2000)
            .map(|_| (random() >> 9) as u8 & (random() >> 9) as u8)
            .collect();
        let [mut a, mut b] = boards.map(|seen| Board {
            chr: chr.clone(),
            seen,
            mirroring,
        });
        for i in 0..2048 {
            let value = (random() >> 7) as u8;
            ahead.nametable_ram[i] = value;
            stepped.nametable_ram[i] = value;
        }
        for i in 0..256 {
            // Bunch the sprites, so that lines overflow and they overlap.
            let value = (random() >> 7) as u8 & if i % 4 == 0 { 0x3F } else { 0xFF };
            ahead.oam[i] = value;
            stepped.oam[i] = value;
        }
        // Dots drawn since the last write, and how often to write at all.
        let calm = [40, 400, 9_000][seed as usize % 3];
        let end = u64::from(ahead.pre_render_line() + 1) * 341 * 3 * ahead.master_divider;
        while stepped.ppu_clock < end {
            let r = random();
            let value = (r >> 16) as u8;
            let register = 0x2000 + (r >> 8) as u16 % 8;
            let value = match register {
                0x2001 if r & 0x70 != 0 => value | 0x18,
                _ => value,
            };
            if r & 1 == 0 {
                ahead.cpu_write(register, value, &mut a);
                stepped.cpu_write(register, value, &mut b);
            } else {
                assert_eq!(
                    ahead.cpu_read(register, &mut a),
                    stepped.cpu_read(register, &mut b)
                );
            }
            let dots = 1 + random() % calm;
            let quiet = stepped.quiet_dots();
            let target = stepped.ppu_clock + u64::from(dots) * stepped.master_divider;
            ahead.run(&mut a, target);
            for dot in 0..dots {
                let before = (stepped.nmi, stepped.scanline);
                stepped.tick(&mut b);
                let wrapped = stepped.scanline < before.1;
                assert!(
                    dot >= quiet || (stepped.nmi == before.0 && !wrapped),
                    "seed {seed}: dot {dot} of {quiet} quiet ones"
                );
                vblanks += u32::from(stepped.nmi_occurred && stepped.dot == 2);
            }
            hits += u32::from(stepped.status & 0x40 != 0);
            overflows += u32::from(stepped.status & 0x20 != 0);
            let place = (stepped.scanline, stepped.dot);
            assert!(a.seen == b.seen, "seed {seed} {place:?}: the board saw");
            a.seen.clear();
            b.seen.clear();
            assert!(
                postcard::to_allocvec(&ahead.without_picture()).expect("encode")
                    == postcard::to_allocvec(&stepped.without_picture()).expect("encode"),
                "seed {seed} {place:?}: the chips differ"
            );
        }
        assert!(ahead.framebuffer == stepped.framebuffer, "seed {seed}");
        assert!(ahead.signal_codes == stepped.signal_codes, "seed {seed}");
    }
    assert!(
        vblanks > 20 && hits > 100 && overflows > 100,
        "{vblanks} vertical blanks, {hits} hits, {overflows} overflows"
    );
}

/// A Dendy's PPU asks for its NMI 20 lines before the pre-render line, as a
/// 2C02 does, though its frame is as long as a 2C07's.
#[test]
fn vertical_blank_starts_on_the_chosen_line() {
    for (pre_render, divider, line, before_picture) in [
        (261, 4, None, 21),
        (311, 5, None, 71),
        (311, 5, Some(291), 21),
    ] {
        let mut ppu = Ppu::new_with_timing(pre_render, divider);
        if let Some(line) = line {
            ppu.set_vblank_line(line);
        }
        let mut board = Board {
            chr: vec![0; 0x2000],
            seen: Vec::new(),
            mirroring: Mirroring::Vertical,
        };
        ppu.arm_nmi();
        while !ppu.nmi {
            ppu.tick(&mut board);
        }
        assert_eq!(ppu.scanline(), ppu.vblank_line());
        assert_eq!(ppu.dot, 2, "the dot after the one that asks");
        let mut dots = 0;
        while ppu.scanline() != 0 {
            ppu.tick(&mut board);
            dots += 1;
        }
        assert_eq!(dots, before_picture * 341 - 2);
        // From here to the next NMI, to the dot, in one go.
        let start = ppu.ppu_clock;
        let dots = u64::from(ppu.quiet_dots());
        assert_eq!(dots, u64::from(ppu.vblank_line()) * 341 + 1);
        ppu.run(&mut board, start + dots * divider);
        assert!(!ppu.nmi);
        ppu.run(&mut board, start + (dots + 1) * divider);
        assert!(ppu.nmi);
    }
}

/// Reading the status as the flag goes up hides it, wherever that is.
#[test]
fn a_late_vertical_blank_can_be_hidden_too() {
    for (line, hidden) in [(291, true), (241, false)] {
        let mut ppu = Ppu::new_with_timing(311, 5);
        ppu.set_vblank_line(291);
        let mut board = Board {
            chr: vec![0; 0x2000],
            seen: Vec::new(),
            mirroring: Mirroring::Vertical,
        };
        while (ppu.scanline, ppu.dot) != (line, 1) {
            ppu.tick(&mut board);
        }
        ppu.cpu_read(0x2002, &mut board);
        while (ppu.scanline, ppu.dot) != (292, 0) {
            ppu.tick(&mut board);
        }
        assert_eq!(ppu.status & 0x80 == 0, hidden, "read on line {line}");
    }
}

/// A saved chip comes back with the usual line, as saves made before the line
/// could be chosen do.
#[test]
fn a_snapshot_leaves_out_the_vertical_blank_line() {
    let usual = Ppu::new_with_timing(311, 5);
    let mut late = usual.clone();
    late.set_vblank_line(291);
    let saved = postcard::to_allocvec(&late).expect("encode");
    assert!(saved == postcard::to_allocvec(&usual).expect("encode"));
    let restored: Ppu = postcard::from_bytes(&saved).expect("decode");
    assert_eq!(restored.vblank_line(), 241);
}

/// Sprite 0 can't hit on the last pixel of a line.
#[test]
fn a_tile_leaves_out_a_hit_on_the_last_pixel() {
    for (pattern, hit) in [(0x01, false), (0x02, true)] {
        let mut ppu = Ppu::new();
        ppu.mask = 0x18;
        ppu.scanline = 0;
        ppu.dot = 249;
        ppu.bg_shift_pattern_lo = 0xFF00;
        ppu.sprite_count = 1;
        ppu.sprite_zero_on_line = true;
        ppu.sprite_x_counters[0] = 248;
        ppu.sprite_patterns_lo[0] = pattern;
        ppu.render_tile();
        assert_eq!(ppu.status & 0x40 != 0, hit, "pattern {pattern:02X}");
    }
}

impl Ppu {
    fn arm_nmi(&mut self) {
        self.nmi_output = true;
    }

    /// A copy to compare often, without the slow part.
    fn without_picture(&mut self) -> Ppu {
        let picture = std::mem::take(&mut self.framebuffer);
        let codes = std::mem::take(&mut self.signal_codes);
        let copy = self.clone();
        self.framebuffer = picture;
        self.signal_codes = codes;
        copy
    }
}
