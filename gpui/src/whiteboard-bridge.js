window.addEventListener('message', (event) => {
    if (event.source !== window) return;
    if (event.data?.type === 'wb-ready') {
        window.ipc.postMessage('whiteboard-ready');
    } else if (['wb-state', 'wb-data', 'wb-save-request', 'wb-committed'].includes(event.data?.type)) {
        window.ipc.postMessage(JSON.stringify(event.data));
    }
});
window.addEventListener('keydown', (event) => {
    if (event.isComposing) return;
    const key = `${Number(event.ctrlKey)}${Number(event.altKey)}${Number(event.shiftKey)}:${event.keyCode}`;
    if (window.noteppKeys?.includes(key)) {
        event.preventDefault();
        event.stopPropagation();
        window.ipc.postMessage(`whiteboard-key:${key}`);
    }
}, true);
window.ipc.postMessage('whiteboard-bridge-installed');
