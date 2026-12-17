window.addEventListener('keydown', (event) => {
    if (event.isComposing) return;
    const key = `${Number(event.ctrlKey)}${Number(event.altKey)}${Number(event.shiftKey)}:${event.keyCode}`;
    const editingText = event.target?.closest?.('input, textarea, [contenteditable="true"]');
    const assigned = window.noteppKeys?.includes(key) || (!editingText && window.noteppImageKeys?.includes(key));
    const legacy = (event.ctrlKey && !event.altKey && ['s', 'w', 'tab'].includes(event.key.toLowerCase()))
        || (!event.ctrlKey && !event.altKey && event.key === 'F6')
        || (!event.ctrlKey && event.altKey && /^[a-z0-9]$/i.test(event.key))
        || (!event.ctrlKey && !event.altKey && !event.shiftKey && event.key === 'F10');
    if (!assigned && !legacy) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (assigned) window.ipc.postMessage(`page-key:${key}`);
}, true);
