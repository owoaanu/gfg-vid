<script>
  import { backgroundTasks, runningTasksCount, dismissTask, clearCompletedTasks } from '../lib/tasks.js';

  let isOpen = false;

  function toggleOpen() {
    isOpen = !isOpen;
  }

  function handleBackdrop(e) {
    if (e.target.classList.contains('activity-overlay')) {
      isOpen = false;
    }
  }

  function formatTime(date) {
    if (!date) return '';
    return new Date(date).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  }
</script>

<div class="activity-hub-container">
  <!-- Status Button / Pill Trigger -->
  <button 
    class="activity-pill"
    class:has-running={$runningTasksCount > 0}
    class:has-items={$backgroundTasks.length > 0}
    on:click={toggleOpen}
    title="Background Task Activity"
    aria-label="Background Task Activity"
  >
    {#if $runningTasksCount > 0}
      <span class="spinner-ring" aria-hidden="true"></span>
      <span class="pill-text">{$runningTasksCount} Active {$runningTasksCount === 1 ? 'Job' : 'Jobs'}</span>
    {:else if $backgroundTasks.length > 0}
      <span class="check-icon">✓</span>
      <span class="pill-text">Tasks Done ({$backgroundTasks.length})</span>
    {:else}
      <span class="idle-icon">⚡</span>
      <span class="pill-text">Tasks</span>
    {/if}
  </button>

  {#if isOpen}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="activity-overlay" on:click={handleBackdrop}>
      <div class="activity-panel">
        <div class="panel-header">
          <div class="panel-title-row">
            <span class="header-icon">⚡</span>
            <h3>Background Operations</h3>
            {#if $runningTasksCount > 0}
              <span class="active-badge">{$runningTasksCount} Running</span>
            {/if}
          </div>
          <div class="panel-actions">
            {#if $backgroundTasks.some(t => t.status !== 'running')}
              <button class="btn-text-sm" on:click={clearCompletedTasks}>Clear Done</button>
            {/if}
            <button class="btn-close-sm" on:click={() => isOpen = false} aria-label="Close">✕</button>
          </div>
        </div>

        <div class="tasks-list">
          {#if $backgroundTasks.length === 0}
            <div class="empty-tasks">
              <span class="empty-icon">📂</span>
              <p>No active or recent background operations</p>
              <span class="empty-hint">Package exports and video rendering will process here quietly without interrupting your workflow.</span>
            </div>
          {:else}
            {#each $backgroundTasks as task (task.id)}
              <div class="task-card" class:running={task.status === 'running'} class:completed={task.status === 'completed'} class:failed={task.status === 'failed'}>
                <div class="task-status-col">
                  {#if task.status === 'running'}
                    <div class="task-spinner"></div>
                  {:else if task.status === 'completed'}
                    <div class="status-check">✓</div>
                  {:else}
                    <div class="status-fail">✕</div>
                  {/if}
                </div>

                <div class="task-info-col">
                  <div class="task-title-line">
                    <span class="task-title">{task.title}</span>
                    <span class="task-time font-mono">{formatTime(task.startedAt)}</span>
                  </div>
                  
                  <div class="task-msg-line">
                    <span class="task-msg">{task.message}</span>
                  </div>

                  {#if task.status === 'running' && task.progress !== null && task.progress !== undefined}
                    <div class="task-progress-bar">
                      <div class="task-progress-fill" style="width: {Math.min(100, Math.max(0, task.progress))}%"></div>
                    </div>
                  {/if}

                  {#if task.result}
                    <div class="task-result-box font-mono">
                      {#if task.result.output_path || task.result.output_file}
                        <span class="result-path">📁 {task.result.output_path || task.result.output_file}</span>
                      {/if}
                      {#if task.result.zip_path}
                        <span class="result-path">📦 {task.result.zip_path}</span>
                      {/if}
                      {#if task.result.bundle_download_url}
                        <a href={task.result.bundle_download_url} class="btn-download-mini" download>
                          ⬇️ Download .zip
                        </a>
                      {/if}
                    </div>
                  {/if}

                  {#if task.error}
                    <div class="task-error-box">
                      ⚠️ {task.error}
                    </div>
                  {/if}
                </div>

                <button class="btn-dismiss" on:click={() => dismissTask(task.id)} title="Dismiss">
                  ✕
                </button>
              </div>
            {/each}
          {/if}
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .activity-hub-container {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .activity-pill {
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
    padding: 0.35rem 0.75rem;
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-full);
    color: var(--text-secondary);
    font-size: 0.76rem;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.2s ease;
  }

  .activity-pill:hover {
    background: rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
    border-color: var(--border-hover);
  }

  .activity-pill.has-running {
    background: rgba(99, 102, 241, 0.15);
    border-color: rgba(99, 102, 241, 0.4);
    color: #c7d2fe;
    box-shadow: 0 0 12px rgba(99, 102, 241, 0.25);
  }

  .activity-pill.has-items:not(.has-running) {
    background: rgba(16, 185, 129, 0.1);
    border-color: rgba(16, 185, 129, 0.3);
    color: #34d399;
  }

  .spinner-ring {
    width: 12px;
    height: 12px;
    border: 2px solid rgba(199, 210, 254, 0.3);
    border-top-color: #818cf8;
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  .check-icon {
    font-weight: bold;
    color: #34d399;
  }

  .idle-icon {
    font-size: 0.85rem;
  }

  .pill-text {
    white-space: nowrap;
  }

  /* Dropdown Popover */
  .activity-overlay {
    position: fixed;
    top: 0;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 1000;
    background: transparent;
  }

  .activity-panel {
    position: absolute;
    top: 3.5rem;
    right: 1.5rem;
    width: 440px;
    max-width: 90vw;
    background: #0F1422;
    border: 1px solid rgba(99, 102, 241, 0.3);
    border-radius: var(--radius-lg);
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.65), 0 0 20px rgba(99, 102, 241, 0.15);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    max-height: 520px;
  }

  .panel-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 0.85rem 1.15rem;
    background: #141B2D;
    border-bottom: 1px solid var(--border-subtle);
  }

  .panel-title-row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .header-icon {
    font-size: 1rem;
    color: var(--accent-primary);
  }

  .panel-header h3 {
    font-size: 0.88rem;
    font-weight: 700;
    color: var(--text-primary);
    margin: 0;
  }

  .active-badge {
    background: rgba(99, 102, 241, 0.2);
    border: 1px solid rgba(99, 102, 241, 0.4);
    color: #818cf8;
    font-size: 0.68rem;
    font-weight: 700;
    padding: 0.1rem 0.4rem;
    border-radius: var(--radius-full);
  }

  .panel-actions {
    display: flex;
    align-items: center;
    gap: 0.6rem;
  }

  .btn-text-sm {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 0.72rem;
    cursor: pointer;
  }

  .btn-text-sm:hover {
    color: var(--text-primary);
  }

  .btn-close-sm {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 0.9rem;
    cursor: pointer;
  }

  .btn-close-sm:hover {
    color: var(--text-primary);
  }

  .tasks-list {
    padding: 0.85rem;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 0.65rem;
  }

  .empty-tasks {
    padding: 2rem 1rem;
    text-align: center;
    color: var(--text-muted);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.4rem;
  }

  .empty-icon {
    font-size: 1.8rem;
    margin-bottom: 0.25rem;
  }

  .empty-tasks p {
    font-size: 0.85rem;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .empty-hint {
    font-size: 0.72rem;
    line-height: 1.4;
    max-width: 280px;
  }

  .task-card {
    display: flex;
    align-items: flex-start;
    gap: 0.75rem;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    padding: 0.75rem;
    transition: all 0.2s ease;
  }

  .task-card.running {
    border-color: rgba(99, 102, 241, 0.35);
    background: rgba(99, 102, 241, 0.04);
  }

  .task-card.completed {
    border-color: rgba(16, 185, 129, 0.25);
  }

  .task-card.failed {
    border-color: rgba(239, 68, 68, 0.3);
  }

  .task-status-col {
    padding-top: 0.1rem;
  }

  .task-spinner {
    width: 16px;
    height: 16px;
    border: 2px solid rgba(99, 102, 241, 0.2);
    border-top-color: var(--accent-primary);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  .status-check {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: rgba(16, 185, 129, 0.2);
    color: #34d399;
    font-size: 0.7rem;
    font-weight: bold;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .status-fail {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: rgba(239, 68, 68, 0.2);
    color: #f87171;
    font-size: 0.7rem;
    font-weight: bold;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .task-info-col {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    min-width: 0;
  }

  .task-title-line {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 0.5rem;
  }

  .task-title {
    font-size: 0.82rem;
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .task-time {
    font-size: 0.68rem;
    color: var(--text-muted);
  }

  .task-msg {
    font-size: 0.72rem;
    color: var(--text-secondary);
  }

  .task-progress-bar {
    width: 100%;
    height: 5px;
    background: rgba(255, 255, 255, 0.08);
    border-radius: 999px;
    overflow: hidden;
    margin-top: 0.35rem;
  }

  .task-progress-fill {
    height: 100%;
    background: linear-gradient(90deg, #6366f1, #22d3ee);
    transition: width 0.2s ease;
  }

  .task-result-box {
    margin-top: 0.35rem;
    padding: 0.45rem;
    background: rgba(0, 0, 0, 0.35);
    border-radius: var(--radius-sm);
    font-size: 0.72rem;
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
  }

  .result-path {
    color: #93c5fd;
    word-break: break-all;
  }

  .btn-download-mini {
    align-self: flex-start;
    background: var(--accent-emerald);
    color: #064e3b;
    font-weight: 700;
    padding: 0.2rem 0.55rem;
    border-radius: var(--radius-sm);
    text-decoration: none;
    font-size: 0.7rem;
    margin-top: 0.15rem;
  }

  .task-error-box {
    margin-top: 0.35rem;
    padding: 0.45rem;
    background: rgba(239, 68, 68, 0.15);
    border-left: 2px solid var(--color-danger);
    color: #fca5a5;
    font-size: 0.72rem;
    border-radius: var(--radius-sm);
  }

  .btn-dismiss {
    background: transparent;
    border: none;
    color: var(--text-muted);
    font-size: 0.8rem;
    cursor: pointer;
    padding: 0.15rem;
  }

  .btn-dismiss:hover {
    color: var(--text-primary);
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .font-mono {
    font-family: var(--font-mono);
  }
</style>
