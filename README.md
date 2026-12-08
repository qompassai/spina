# spina

Clean-room Spine skeleton/animation transcoder. Reads Spine `.skel` / `.json`
skeletons (3.6-4.3) into the estate model and emits the estate rig format plus
`torogao-motion-clip/2` clips. Estate-authored; no Esoteric code.

`spina` - Latin: spine, thorn. Renamed from the working name `spine-transcode`
at repo establishment (2026-12-08); the reader-completion stack (census
249/253, selftest 28/28) is the initial landing.

## Usage

    spina census <file...>        per-file read census (JSON lines)
    spina transcode <file> <outdir>
    spina verify <file>
    spina oracle <file> <dir>
    spina selftest                verifier-clause positive controls

## Licence

MIT
