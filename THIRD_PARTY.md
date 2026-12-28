# Third-party work in Lucerna Presenter

In this repository:

| What | License | Where |
| --- | --- | --- |
| [Inter](https://rsms.me/inter/) typeface | SIL Open Font License 1.1 | `apps/desktop/assets/fonts/OFL.txt` |
| [Lucide](https://lucide.dev/) icons | ISC | `apps/desktop/assets/icons/LICENSE.txt` |

Used by the built app and shipped with it, except that on Linux GStreamer comes from the system:

| What | License |
| --- | --- |
| [GPUI](https://github.com/zed-industries/gpui), with changes ([vendor](vendor/README.md)) | Apache License 2.0 |
| [GStreamer](https://gstreamer.freedesktop.org/) and its plugins | LGPL 2.1 or later; some plugins GPL 2 or later |
| [libvmx](https://github.com/openmediatransport/libvmx), the picture codec of [Open Media Transport](https://github.com/openmediatransport) ([copy](vendor/libvmx/README.md)) | MIT |
| [Chromium Embedded Framework](https://github.com/chromiumembedded/cef) and Chromium | BSD 3-Clause, with the licenses of the parts Chromium contains |

Fetched only when you ask for one, in Library, Bibles: translations in the public domain from [Open Bibles](https://github.com/seven1m/open-bibles).

The hymns in Library, New, "Find a song online": words in the public domain from the [Open Hymnal Project](https://github.com/mzealey/openhymnal). Its search on the internet asks [LRCLIB](https://lrclib.net), which gets the words you type and nothing else, and only when you press Enter or "Search the web". Lucerna reads LRCLIB's [lyricsfile](https://github.com/tranxuanthang/lyricsfile) format (YAML) for the words and the time of each line, and keeps that file with the song. The format has no field for verses and choruses: Lucerna uses the labels people typed into the words, and otherwise works the parts out from what repeats and where the singing pauses.

The American English dictionary for spell check: made from [SCOWL](https://github.com/en-wl/wordlist) for Hunspell, with its license in `apps/desktop/assets/dictionaries/LICENSE.txt`.

The speech recognition for live captions, downloaded only when you ask for it in Setup, Add-ons: [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) (Apache License 2.0) with [ONNX Runtime](https://github.com/microsoft/onnxruntime) (MIT), and NVIDIA's speech model [Nemotron 3.5 ASR streaming 0.6b](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b) (OpenMDW License 1.1), as sherpa-onnx converted it.

The weather on slides comes from [Open-Meteo](https://open-meteo.com/) ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). It is asked only once you pick a place, and gets that place and nothing else.

The Rust libraries Lucerna uses are listed in `Cargo.lock`; each carries its own license, and all of them can be combined with the GPL version 3. Every download has their texts in it: in the `licenses` folder on Windows, in `/usr/share/doc/lucerna-presenter` on Linux, and in the app's `Contents/Resources/licenses` on macOS.
