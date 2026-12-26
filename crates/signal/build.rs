#![forbid(unsafe_code)]

fn main() -> std::io::Result<()> {
    let definitions = [
        "protos/SignalService.proto",
        "protos/DeviceMessages.proto",
        "protos/Groups.proto",
    ];
    prost_build::compile_protos(&definitions, &["protos"])
}
