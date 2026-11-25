import { writable, derived } from 'svelte/store';
import { logToTerminal } from './api.js';

/**
 * Background Tasks Store (Non-disruptive)
 * Used for exports, rendering, and other tasks that don't block ongoing user interaction.
 */
export const backgroundTasks = writable([]);

/**
 * Derived count of currently running background tasks
 */
export const runningTasksCount = derived(backgroundTasks, ($tasks) => {
  return $tasks.filter(t => t.status === 'running').length;
});

let taskIdCounter = 1;

/**
 * Run a non-disruptive background task with reactive tracking and notifications
 * @param {Object} options
 * @param {string} options.title - Human readable name, e.g. "Exporting Episode #5 Package"
 * @param {string} [options.type='generic'] - 'export' | 'render' | 'generic'
 * @param {Function} options.action - Async function performing the task
 * @param {Function} [options.onSuccess] - Callback when task succeeds
 * @param {Function} [options.onError] - Callback when task fails
 */
export async function runBackgroundTask({ title, type = 'generic', action, onSuccess, onError }) {
  const taskId = `task_${Date.now()}_${taskIdCounter++}`;
  const newTask = {
    id: taskId,
    title,
    type,
    status: 'running',
    startedAt: new Date(),
    completedAt: null,
    message: 'Processing in background...',
    progress: null,
    result: null,
    error: null,
  };

  backgroundTasks.update(tasks => [newTask, ...tasks]);
  await logToTerminal('INFO', `[Background Task Started] ${title} (${taskId})`, 'BACKGROUND_TASK');

  try {
    const result = await action((progressMsg, percent = null) => {
      backgroundTasks.update(tasks => tasks.map(t => {
        if (t.id === taskId) {
          return {
            ...t,
            message: progressMsg,
            progress: percent !== null && percent !== undefined ? Number(percent) : t.progress,
          };
        }
        return t;
      }));
    });

    backgroundTasks.update(tasks => tasks.map(t => {
      if (t.id === taskId) {
        return {
          ...t,
          status: 'completed',
          completedAt: new Date(),
          message: 'Completed successfully',
          progress: 100,
          result,
        };
      }
      return t;
    }));

    await logToTerminal('INFO', `[Background Task Complete] ${title}`, 'BACKGROUND_TASK');
    if (onSuccess) onSuccess(result);
    return result;
  } catch (err) {
    const errorString = typeof err === 'string' ? err : (err?.message || JSON.stringify(err));
    backgroundTasks.update(tasks => tasks.map(t => {
      if (t.id === taskId) {
        return {
          ...t,
          status: 'failed',
          completedAt: new Date(),
          message: `Failed: ${errorString}`,
          error: errorString,
        };
      }
      return t;
    }));

    await logToTerminal('ERROR', `[Background Task Failed] ${title}: ${errorString}`, 'BACKGROUND_TASK');
    if (onError) onError(err);
    throw err;
  }
}

export function dismissTask(taskId) {
  backgroundTasks.update(tasks => tasks.filter(t => t.id !== taskId));
}

export function clearCompletedTasks() {
  backgroundTasks.update(tasks => tasks.filter(t => t.status === 'running'));
}

/**
 * Disruptive Action Blocking Loader Store
 * Used when an ongoing process WILL be affected by user actions (e.g. Ingestion & Analysis)
 */
export const blockingLoader = writable({
  isActive: false,
  title: '',
  stage: '',
  subtext: '',
});

export function showBlockingLoader(title, stage = 'Processing...', subtext = 'Please wait while this operation completes') {
  blockingLoader.set({
    isActive: true,
    title,
    stage,
    subtext,
  });
}

export function updateBlockingLoader(stage, subtext = null) {
  blockingLoader.update(s => ({
    ...s,
    stage,
    subtext: subtext !== null ? subtext : s.subtext,
  }));
}

export function hideBlockingLoader() {
  blockingLoader.set({
    isActive: false,
    title: '',
    stage: '',
    subtext: '',
  });
}
