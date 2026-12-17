(() => {
    const buttons = ['copy', 'undo', 'redo', 'del'].map(id => document.getElementById(id));
    let previous;
    const report = () => {
        const state = buttons.map(button => Number(!button.disabled)).join('');
        if (state !== previous) {
            previous = state;
            window.ipc.postMessage(`image-controls:${state}`);
        }
    };
    const observer = new MutationObserver(report);
    buttons.forEach(button => observer.observe(button, { attributes: true, attributeFilter: ['disabled'] }));
    report();
})();
