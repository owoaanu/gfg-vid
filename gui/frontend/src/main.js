import { mount } from 'svelte'
import './app.css'
import App from './App.svelte'
import { logToTerminal } from './lib/api.js'

// ---------------------------------------------------------------------------
// Global Terminal Error & Diagnostic Bridge
// Automatically redirects any browser-level exceptions to the terminal output
// ---------------------------------------------------------------------------

window.addEventListener('error', (event) => {
  const message = `${event.message} at ${event.filename}:${event.lineno}:${event.colno}`;
  logToTerminal('ERROR', message, 'RUNTIME_ERROR');
});

window.addEventListener('unhandledrejection', (event) => {
  const reason = event.reason?.stack || event.reason?.message || String(event.reason);
  logToTerminal('ERROR', `Unhandled Promise Rejection: ${reason}`, 'UNHANDLED_PROMISE');
});

// Proxy console.error to terminal
const originalConsoleError = console.error;
console.error = function (...args) {
  originalConsoleError.apply(console, args);
  const formatted = args.map(a => (typeof a === 'object' ? JSON.stringify(a) : String(a))).join(' ');
  logToTerminal('ERROR', formatted, 'CONSOLE_ERROR');
};

const originalConsoleWarn = console.warn;
console.warn = function (...args) {
  originalConsoleWarn.apply(console, args);
  const formatted = args.map(a => (typeof a === 'object' ? JSON.stringify(a) : String(a))).join(' ');
  logToTerminal('WARN', formatted, 'CONSOLE_WARN');
};

logToTerminal('INFO', 'GFG Pipeline Studio frontend initialized on native Tauri runtime', 'INIT');

const app = mount(App, {
  target: document.getElementById('app'),
})

export default app
