#!/usr/bin/env python3
"""Offline test of the bad-block check in the hardened EDL writer patch.

Takes block_is_bad() and program_linout() out of the patch itself and runs them against a simulated
controller, so it needs neither edl nor a device. It checks the logic and the fail-closed paths, not
the hardware behaviour the model assumes. Usage: edl-bad-block.py [patch]
"""

import re
import sys
import textwrap
import types
from pathlib import Path

DEFAULT = "re/edl-nand-write/edl-streaming-direct-write-hardened.patch"
PATCH = (
    Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent.parent / DEFAULT
)
CFG0, CFG1, ECC = 0x290409C0, 0x08045D5C, 0x42040D10
SCRUB = [126, 127, 128]


def load(name):
    # A "+++ b/file" header stays in, as "++ b/file": it ends the last
    # function of the file before it.
    added = [
        line[1:] for line in PATCH.read_text().splitlines() if line.startswith("+")
    ]
    start = next(
        i for i, line in enumerate(added) if line.startswith(f"    def {name}(")
    )
    end = next(
        (i for i in range(start + 1, len(added)) if re.match(r" {0,4}\S", added[i])),
        len(added),
    )
    bar = types.SimpleNamespace(show_progress=lambda **_: None)
    scope = {"progress": lambda _: bar}
    exec(textwrap.dedent("\n".join(added[start:end])), scope)  # noqa: S102
    return scope[name]


class Regs:
    def __init__(self, sim):
        object.__setattr__(self, "sim", sim)

    def __getattr__(self, name):
        return self.sim.read(name)

    def __setattr__(self, name, value):
        self.sim.write(name, value)


class Sim:
    """The marker of codeword n shows in NAND_BUFFER_STATUS after n reads; only the last one is real."""

    nanddevice = types.SimpleNamespace(
        NAND_CMD_PRG_PAGE_ALL=0x39, NAND_CMD_PAGE_READ_ALL=0x34, NAND_FLASH_BUFFER=0
    )
    block_is_bad = load("block_is_bad")
    program_linout = load("program_linout")

    def __init__(self, bad=None, override=None, at=None, stuck=(), **regs):
        self.reg = {
            "NAND_DEV0_CFG0": CFG0,
            "NAND_DEV0_CFG1": CFG1,
            "NAND_DEV0_ECC_CFG": ECC,
        } | regs
        self.start = dict(self.reg)
        self.reg |= {"NAND_ADDR0": 0, "NAND_ADDR1": 0}
        self.settings = types.SimpleNamespace(
            sectorsize=512,
            sectors_per_page=8,
            num_pages_per_blk=64,
            OOBSIZE=256,
            PAGESIZE=4096,
        )
        self.bad, self.override = bad or {}, override or {}
        self.at, self.stuck = (
            at,
            stuck,
        )  # fault only at (block, page, codeword); unwritable registers
        self.regs, self.addr, self.cw, self.reading = Regs(self), (0, 0), 0, False
        self.erased, self.errors = [], []

    def read(self, name):
        # Overrides apply to the pre-scan only, so an abort is due to the scan and not a later check.
        here = self.at is None or self.at == (*self.addr, self.cw)
        if (
            name in self.override
            and here
            and (self.reading or name.startswith("NAND_DEV0"))
        ):
            return self.override[name]
        if name == "NAND_FLASH_STATUS":
            return 0xE000A0
        if name == "NAND_BUFFER_STATUS":
            real = self.reading and self.cw == 8
            return (self.bad.get(self.addr, 0xFF) if real else 0xFF) << 16
        return self.reg[name]

    def write(self, name, value):
        if name in self.stuck:
            return
        self.reg[name] = value
        if name == "NAND_FLASH_CMD":
            self.cw, self.reading = 0, value == 0x34
        elif name == "NAND_EXEC_CMD" and self.reading:
            assert self.reg["NAND_DEV0_ECC_CFG"] & 1, "marker read with ECC on"
            assert self.reg["NAND_DEV0_CFG1"] & 1, "marker read with ECC on"
            self.cw += 1

    def nand_reset(self):
        self.cw, self.reading = 0, False

    def nandwait(self):
        pass

    def nand_post(self):
        pass

    def bch_reset(self):
        pass

    def set_address(self, block, page):
        self.regs.NAND_ADDR0 = (block * 64 + page) << 16 & 0xFFFFFFFF
        self.regs.NAND_ADDR1 = (block * 64 + page) >> 16 & 0xFF
        addr = self.reg["NAND_ADDR1"] << 16 | self.reg["NAND_ADDR0"] >> 16
        self.addr = divmod(addr, 64)

    def block_erase(self, block):
        self.reading = False
        self.erased.append(block)

    def memwrite(self, _addr, _data):
        return True

    def error(self, message):
        self.errors.append(message)


def main():
    fails = []

    def case(name, sim, good=False):
        ok = sim.program_linout(126, bytes(3 * 64 * 4096), (126, 129), False)
        restored = all(sim.reg[k] == v for k, v in sim.start.items() if "DEV0" in k)
        if ok is not good or sim.erased != (SCRUB if good else []) or not restored:
            fails.append(
                f"{name}: returned {ok}, erased {sim.erased}, registers restored {restored}"
            )
        if not good and not sim.errors:
            fails.append(f"{name}: no error message")

    case("good blocks are written", Sim(), good=True)
    for block in SCRUB:
        for page in (0, 1):
            case(f"marker on block {block} page {page}", Sim(bad={(block, page): 0}))
    case("partly cleared marker", Sim(bad={(127, 0): 0x7F}))
    for status in (-1, False, None, 0xFFFFFFFF):
        case(
            f"NAND_BUFFER_STATUS={status}", Sim(override={"NAND_BUFFER_STATUS": status})
        )
    for status in (-1, False, None, 0xFFFFFFFF, 0xE000B0, 0xE001A0, 0xE000A1):
        case(f"NAND_FLASH_STATUS={status}", Sim(override={"NAND_FLASH_STATUS": status}))
    for reg in ("NAND_DEV0_CFG0", "NAND_DEV0_CFG1", "NAND_DEV0_ECC_CFG"):
        for value in (-1, False, None, 0xFFFFFFFF):
            case(f"{reg}={value}", Sim(override={reg: value}))
    case("CFG0 with 528-byte codewords", Sim(NAND_DEV0_CFG0=0x2A0409C0))
    case("CFG0 with 4 codewords", Sim(NAND_DEV0_CFG0=0x290408C0))
    case("CFG1 with another marker position", Sim(NAND_DEV0_CFG1=0x0804645C))
    case("CFG1 with the marker in the spare area", Sim(NAND_DEV0_CFG1=CFG1 | 1 << 16))
    case("CFG1 with a 16-bit bus", Sim(NAND_DEV0_CFG1=CFG1 | 2))
    case("CFG1 without BCH", Sim(NAND_DEV0_CFG1=CFG1 & ~(1 << 27)))
    case("ECC_CFG with 4-bit BCH", Sim(NAND_DEV0_ECC_CFG=0x42040700))

    for reg in ("NAND_DEV0_CFG1", "NAND_DEV0_ECC_CFG"):
        case(f"{reg} does not accept writes", Sim(stuck=(reg,)))
    case("address does not accept writes", Sim(stuck=("NAND_ADDR0",)))
    case("CFG0 with 512 data bytes", Sim(NAND_DEV0_CFG0=CFG0 & ~(4 << 9)))
    case("ECC_CFG with 512 data bytes", Sim(NAND_DEV0_ECC_CFG=ECC & ~(4 << 16)))
    if Sim(NAND_DEV0_CFG0=CFG0 | 3 << 19).block_is_bad(127) != 0:
        fails.append("the unused Reed-Solomon size in CFG0 is not ignored")
    for name, value in (("PAGESIZE", 2048), ("sectors_per_page", 4)):
        sim = Sim()
        setattr(sim.settings, name, value)
        if sim.block_is_bad(127) is not None:
            fails.append(f"{name}={value} is accepted")
    late = {"NAND_FLASH_STATUS": 0xE000B0}
    case(
        "read error in the last codeword of the last page",
        Sim(override=late, at=(128, 1, 8)),
    )
    case("NAND_BUFFER_STATUS=0", Sim(override={"NAND_BUFFER_STATUS": 0}))

    for want, sim in (
        (0, Sim()),
        (1, Sim(bad={(127, 1): 0})),
        (None, Sim(override={"NAND_BUFFER_STATUS": -1})),
        (None, Sim(override=late, at=(127, 1, 8))),
    ):
        got = sim.block_is_bad(127)
        if got is not want:
            fails.append(f"block_is_bad() returned {got}, expected {want}")

    if "check_block(" in "\n".join(
        line
        for line in PATCH.read_text().splitlines()
        if line.startswith("+") and not line[1:].lstrip().startswith("#")
    ):
        fails.append("the patch still calls check_block()")
    print("\n".join(fails) if fails else "all EDL bad-block tests passed")
    return bool(fails)


if __name__ == "__main__":
    sys.exit(main())
