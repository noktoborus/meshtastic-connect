export default function loading() {
    const status = document.getElementById("loading_text");
    const formatBytes = new Intl.NumberFormat(undefined, {
        style: "unit", unit: "megabyte", maximumFractionDigits: 1,
    });
    const size = bytes => formatBytes.format(bytes / 1_000_000);

    return {
        onProgress: ({ current, total }) => {
            status.textContent = total
                ? `Downloaded ${size(current)} of ${size(total)}`
                : `Downloaded ${size(current)}`;
        },
        onSuccess: () => { status.textContent = "Starting Softnode…"; },
        onFailure: error => {
            status.textContent = "Could not load Softnode.";
            console.error(error);
        },
    };
}
