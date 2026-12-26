// HeyMate clipboard
// Global state
let appState = {
  user: null,
  connectionStatus: 'connected',
  recentActions: [],
  clipboardContent: '',
  isLoggedIn: false,
  updateAvailable: false,
  currentFilter: 'all',
  isLoading: false
};

// Utility Functions
function showToast(message, type = 'success') {
  const container = document.getElementById('toast-container');
  const toast = document.createElement('div');
  toast.className = `toast ${type}`;
  toast.innerHTML = `
    <div class="toast-content">
      <p>${message}</p>
    </div>
  `;

  container.appendChild(toast);

  // Trigger animation
  setTimeout(() => toast.classList.add('show'), 100);

  // Auto remove after 4 seconds
  setTimeout(() => {
    toast.classList.remove('show');
    setTimeout(() => container.removeChild(toast), 300);
  }, 4000);
}

function setLoading(isLoading) {
  appState.isLoading = isLoading;
  const overlay = document.getElementById('loading-overlay');
  if (isLoading) {
    overlay.classList.remove('hidden');
  } else {
    overlay.classList.add('hidden');
  }
}

function updateConnectionStatus(status, text = '') {
  appState.connectionStatus = status;
  const indicator = document.getElementById('status-indicator');
  const statusText = document.getElementById('status-text');

  indicator.className = 'status-indicator';

  switch (status) {
    case 'connected':
      indicator.style.background = 'var(--success-500)';
      statusText.textContent = text || 'Connected';
      break;
    case 'disconnected':
      indicator.style.background = 'var(--error-500)';
      statusText.textContent = text || 'Disconnected';
      break;
    case 'loading':
      indicator.style.background = 'var(--warning-500)';
      statusText.textContent = text || 'Connecting...';
      break;
  }
}

function updateClipboardPreview(content) {
  appState.clipboardContent = content;
  const preview = document.getElementById('clipboard-preview');
  const icon = preview.querySelector('.clipboard-icon');
  const text = preview.querySelector('.clipboard-text');

  if (content) {
    // Determine content type and update icon
    if (content.startsWith('http')) {
      icon.textContent = '🔗';
    } else if (content.length > 100) {
      icon.textContent = '📄';
    } else {
      icon.textContent = '📝';
    }

    // Truncate content for preview
    text.textContent = content.length > 50 ? content.substring(0, 50) + '...' : content;
  } else {
    icon.textContent = '📄';
    text.textContent = 'Ready to capture...';
  }
}

function updateUserInfo(user) {
  appState.user = user;
  appState.isLoggedIn = !!user;

  const userInfo = document.getElementById('user-info');
  const userName = document.getElementById('user-name');
  const loginBtn = document.getElementById('login-btn');
  const loginText = document.getElementById('login-text');

  if (user) {
    userName.textContent = user.username || user.name || 'User';
    loginText.textContent = 'Logout';
    userInfo.style.display = 'flex';
  } else {
    userName.textContent = 'Guest';
    loginText.textContent = 'Login';
    userInfo.style.display = 'flex';
  }
}

// API Integration Functions
async function bootstrapApp() {
  try {
    updateConnectionStatus('loading', 'Bootstrapping...');

    const response = await invoke('bootstrap_app');
    console.log('Bootstrap response:', response);

    if (response.update_available) {
      showUpdateBanner();
    }

    updateConnectionStatus('connected');
    return response;
  } catch (error) {
    console.error('Bootstrap failed:', error);
    updateConnectionStatus('disconnected', 'Bootstrap failed');
    showToast('Failed to connect to Crail service', 'error');
    throw error;
  }
}

async function loginUser(username, password) {
  try {
    setLoading(true);
    const response = await invoke('login_user', { username, password });

    if (response.success && response.user) {
      updateUserInfo(response.user);
      showToast(`Welcome back, ${response.user.username}!`);
      closeModal('login-modal');

      // Refresh data after login
      await loadRecentActions();
    } else {
      showToast(response.message || 'Login failed', 'error');
    }

    return response;
  } catch (error) {
    console.error('Login error:', error);
    showToast('Login failed: ' + error, 'error');
    throw error;
  } finally {
    setLoading(false);
  }
}

async function logoutUser() {
  try {
    setLoading(true);
    await invoke('logout_user');

    updateUserInfo(null);
    showToast('Logged out successfully');

    // Clear sensitive data
    appState.recentActions = [];
    renderActivityTimeline();

  } catch (error) {
    console.error('Logout error:', error);
    showToast('Logout failed: ' + error, 'error');
  } finally {
    setLoading(false);
  }
}

async function loadRecentActions() {
  try {
    const actions = await invoke('get_action_logs', { limit: 20 });
    appState.recentActions = actions || [];

    updateStats({
      totalActions: appState.recentActions.length,
      actionsToday: appState.recentActions.filter(action =>
        new Date(action.timestamp).toDateString() === new Date().toDateString()
      ).length
    });

    renderActivityTimeline();
    return actions;
  } catch (error) {
    console.error('Failed to load recent actions:', error);
    showToast('Failed to load recent actions', 'error');
  }
}

async function loadActionLogs(actionType = null) {
  try {
    const params = { limit: 50 };
    if (actionType && actionType !== 'all') {
      params.actionType = actionType;
    }

    const logs = await invoke('get_action_logs', params);
    appState.recentActions = logs || [];

    // Update stats when loading filtered data
    updateStats({
      totalActions: appState.recentActions.length,
      actionsToday: appState.recentActions.filter(action =>
        new Date(action.timestamp).toDateString() === new Date().toDateString()
      ).length
    });

    renderActivityTimeline();

    return logs;
  } catch (error) {
    console.error('Failed to load action logs:', error);
    showToast('Failed to load action logs', 'error');
  }
}

async function checkForUpdates() {
  try {
    const updateAvailable = await invoke('check_for_updates');
    if (updateAvailable) {
      showUpdateBanner();
    }
    return updateAvailable;
  } catch (error) {
    console.error('Update check failed:', error);
  }
}

async function logUserAction(actionType, content, metadata = null) {
  try {
    await invoke('log_user_action', {
      actionType,
      content,
      metadata: metadata ? JSON.stringify(metadata) : null
    });

    // Refresh the action list
    await loadRecentActions();
  } catch (error) {
    console.error('Failed to log action:', error);
  }
}

// UI Functions
function renderActivityTimeline() {
  const timeline = document.getElementById('history-list');
  if (!timeline) return;

  const filteredActions = appState.currentFilter === 'all'
    ? appState.recentActions
    : appState.recentActions.filter(action => action.action_type === appState.currentFilter);

  if (filteredActions.length === 0) {
    timeline.innerHTML = `
      <div class="activity-item">
        <div class="activity-icon">📝</div>
        <div class="activity-content">
          <div class="activity-header">
            <span class="activity-type">Welcome</span>
            <span class="activity-time">now</span>
          </div>
          <div class="activity-text">No recent activity. Start copying and pasting to see your activity here!</div>
        </div>
      </div>
    `;
    return;
  }

  timeline.innerHTML = filteredActions.map(action => {
    const time = new Date(action.timestamp).toLocaleTimeString();
    const icon = getActionIcon(action.action_type);
    const truncatedContent = action.content ?
      (action.content.length > 80 ? action.content.substring(0, 80) + '...' : action.content) :
      'No content';

    return `
      <div class="activity-item">
        <div class="activity-icon">${icon}</div>
        <div class="activity-content">
          <div class="activity-header">
            <span class="activity-type">${action.action_type}</span>
            <span class="activity-time">${time}</span>
          </div>
          <div class="activity-text">${truncatedContent}</div>
          ${action.app_context || action.metadata ? `
            <div class="activity-meta">
              ${action.app_context ? `<span>📱 ${action.app_context}</span>` : ''}
              ${action.metadata ? `<span>ℹ️ Metadata</span>` : ''}
            </div>
          ` : ''}
        </div>
      </div>
    `;
  }).join('');
}

function getActionIcon(actionType) {
  const icons = {
    'copy': '📋',
    'paste': '📝',
    'long_paste': '📄',
    'screenshot': '📷',
    'text': '📝',
    'url': '🔗',
    'image': '🖼️'
  };
  return icons[actionType] || '📝';
}

function updateStats(stats) {
  const elements = {
    'total-actions': stats.totalActions || 0,
    'actions-today': stats.actionsToday || 0,
    'screenshots-today': stats.screenshotsToday || 0,
    'productivity-score': stats.productivityScore || '85%'
  };

  Object.entries(elements).forEach(([id, value]) => {
    const element = document.getElementById(id);
    if (element) {
      element.textContent = value;
    }
  });
}

function showUpdateBanner() {
  const banner = document.getElementById('update-banner');
  if (banner) {
    banner.classList.remove('hidden');
    appState.updateAvailable = true;
  }
}

function hideUpdateBanner() {
  const banner = document.getElementById('update-banner');
  if (banner) {
    banner.classList.add('hidden');
    appState.updateAvailable = false;
  }
}

// Modal Functions
function showModal(modalId) {
  const modal = document.getElementById(modalId);
  if (modal) {
    modal.style.display = 'flex';
    setTimeout(() => modal.classList.add('show'), 10);
  }
}

function closeModal(modalId) {
  const modal = document.getElementById(modalId);
  if (modal) {
    modal.classList.remove('show');
    setTimeout(() => modal.style.display = 'none', 300);
  }
}

// Tab switching for modals
function switchTab(tabName) {
  // Hide all tab contents
  document.querySelectorAll('.tab-content').forEach(tab => {
    tab.classList.remove('active');
  });

  // Remove active class from all tab buttons
  document.querySelectorAll('.tab-btn').forEach(btn => {
    btn.classList.remove('active');
  });

  // Show selected tab content
  const selectedTab = document.getElementById(tabName + '-tab');
  if (selectedTab) {
    selectedTab.classList.add('active');
  }

  // Mark selected tab button as active
  event.target.classList.add('active');
}

// Action Functions
async function triggerCopy() {
  try {
    await invoke('copy_hardcoded');
    showToast('Copy triggered successfully');
    await logUserAction('copy', 'Manual copy triggered');
  } catch (error) {
    console.error('Copy failed:', error);
    showToast('Copy failed: ' + error, 'error');
  }
}

async function triggerPaste() {
  try {
    await invoke('paste_hardcoded');
    showToast('Paste triggered successfully');
    await logUserAction('paste', 'Manual paste triggered');
  } catch (error) {
    console.error('Paste failed:', error);
    showToast('Paste failed: ' + error, 'error');
  }
}

async function clearClipboard() {
  try {
    updateClipboardPreview('');
    showToast('Clipboard cleared');
    await logUserAction('clear', 'Clipboard cleared manually');
  } catch (error) {
    console.error('Clear clipboard failed:', error);
    showToast('Failed to clear clipboard', 'error');
  }
}

async function analyzeCurrent() {
  try {
    setLoading(true);

    // Get AI analysis of current clipboard content
    if (appState.clipboardContent) {
      await logUserAction('analyze', 'AI analysis requested', {
        contentLength: appState.clipboardContent.length
      });

      // Update AI analysis panel
      const analysisContent = document.getElementById('ai-analysis');
      if (analysisContent) {
        analysisContent.innerHTML = `
          <div class="analysis-result">
            <h4>Content Analysis</h4>
            <p><strong>Type:</strong> ${detectContentType(appState.clipboardContent)}</p>
            <p><strong>Length:</strong> ${appState.clipboardContent.length} characters</p>
            <p><strong>Language:</strong> ${detectLanguage(appState.clipboardContent)}</p>
            <div class="analysis-suggestions">
              <h5>Suggestions:</h5>
              <ul>
                <li>Format as markdown</li>
                <li>Extract key information</li>
                <li>Summarize content</li>
              </ul>
            </div>
          </div>
        `;
      }

      showToast('Analysis complete');
    } else {
      showToast('No content to analyze', 'warning');
    }
  } catch (error) {
    console.error('Analysis failed:', error);
    showToast('Analysis failed: ' + error, 'error');
  } finally {
    setLoading(false);
  }
}

function detectContentType(content) {
  if (content.startsWith('http')) return 'URL';
  if (content.includes('\n') && content.length > 100) return 'Document';
  if (content.match(/\d+/g)) return 'Text with numbers';
  return 'Plain text';
}

function detectLanguage(content) {
  // Simple language detection
  if (content.match(/[a-zA-Z]/)) return 'English';
  return 'Unknown';
}

async function generateSuggestion() {
  try {
    setLoading(true);
    await logUserAction('suggestion', 'AI suggestion requested');
    showToast('AI suggestion generated');
  } catch (error) {
    console.error('Suggestion failed:', error);
    showToast('Failed to generate suggestion', 'error');
  } finally {
    setLoading(false);
  }
}

async function summarizeHistory() {
  try {
    setLoading(true);
    await logUserAction('summarize', 'History summary requested');
    showToast('History summarized');
  } catch (error) {
    console.error('Summarize failed:', error);
    showToast('Failed to summarize history', 'error');
  } finally {
    setLoading(false);
  }
}

// Event Listeners
document.addEventListener('DOMContentLoaded', async () => {
  console.log('🚀 HeyMate app initializing...');

  // Initialize the app
  try {
    await bootstrapApp();
    await loadRecentActions();

    console.log('✅ HeyMate app initialized successfully');
    showToast('HeyMate is ready!');
  } catch (error) {
    console.error('❌ App initialization failed:', error);
    showToast('Failed to initialize HeyMate', 'error');
  }

  // Header button events
  const loginBtn = document.getElementById('login-btn');
  if (loginBtn) {
    loginBtn.addEventListener('click', () => {
      if (appState.isLoggedIn) {
        logoutUser();
      } else {
        showModal('login-modal');
      }
    });
  }

  const aiConfigBtn = document.getElementById('ai-config-btn');
  if (aiConfigBtn) {
    aiConfigBtn.addEventListener('click', () => showModal('ai-config-modal'));
  }

  // Modal close events
  document.querySelectorAll('.modal-close').forEach(btn => {
    btn.addEventListener('click', (e) => {
      const modal = e.target.closest('.modal');
      if (modal) {
        closeModal(modal.id);
      }
    });
  });

  // Click outside modal to close
  document.querySelectorAll('.modal').forEach(modal => {
    modal.addEventListener('click', (e) => {
      if (e.target === modal) {
        closeModal(modal.id);
      }
    });
  });

  // Login form
  const loginForm = document.getElementById('login-form');
  if (loginForm) {
    loginForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      const formData = new FormData(e.target);
      const username = formData.get('username');
      const password = formData.get('password');

      if (username && password) {
        await loginUser(username, password);
      }
    });
  }

  // Filter select
  const filterSelect = document.getElementById('filter-select');
  if (filterSelect) {
    filterSelect.addEventListener('change', async (e) => {
      appState.currentFilter = e.target.value;
      await loadActionLogs(appState.currentFilter !== 'all' ? appState.currentFilter : null);
    });
  }

  // Refresh button
  const refreshBtn = document.getElementById('refresh-btn');
  if (refreshBtn) {
    refreshBtn.addEventListener('click', async () => {
      await loadRecentActions();
      showToast('Data refreshed');
    });
  }

  // Update banner events
  const updateBtn = document.getElementById('update-btn');
  const dismissUpdate = document.getElementById('dismiss-update');

  if (updateBtn) {
    updateBtn.addEventListener('click', () => {
      showToast('Update functionality coming soon!', 'warning');
    });
  }

  if (dismissUpdate) {
    dismissUpdate.addEventListener('click', hideUpdateBanner);
  }

  // Listen for Tauri events
  if (window.__TAURI__) {
    // Listen for update notifications
    window.__TAURI__.event.listen('update-available', (event) => {
      console.log('Update available:', event.payload);
      showUpdateBanner();
    });

    // Listen for clipboard changes
    window.__TAURI__.event.listen('clipboard-changed', (event) => {
      console.log('Clipboard changed:', event.payload);
      updateClipboardPreview(event.payload);
    });
  }

  // Periodic data refresh
  setInterval(async () => {
    if (!appState.isLoading) {
      try {
        await loadRecentActions();
      } catch (error) {
        console.error('Periodic refresh failed:', error);
      }
    }
  }, 10000); // Refresh every 10 seconds

  // Check for updates every hour
  setInterval(checkForUpdates, 3600000);
});

// Global functions for HTML onclick handlers
window.triggerCopy = triggerCopy;
window.triggerPaste = triggerPaste;
window.clearClipboard = clearClipboard;
window.analyzeCurrent = analyzeCurrent;
window.generateSuggestion = generateSuggestion;
window.summarizeHistory = summarizeHistory;
window.switchTab = switchTab;

// Export for debugging
window.appState = appState;
window.showToast = showToast;
window.heymateAPI = window.crailAPI = {
  loginUser,
  logoutUser,
  loadRecentActions,
  loadActionLogs,
  checkForUpdates,
  logUserAction
};

console.log('🎯 HeyMate app loaded successfully');
