
    function toggleAppMenu() {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function showToast(message) {
      const toast = document.getElementById('exhausted-toast');
      document.getElementById('exhausted-toast-msg').textContent = message;
      toast.classList.remove('hidden');
      clearTimeout(window._toastTimer);
      window._toastTimer = setTimeout(() => toast.classList.add('hidden'), 3500);
    }
  
    // cvMenuListener
    document.addEventListener('click', (e) => {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      if (menu && btn && !menu.classList.contains('hidden') && !menu.contains(e.target) && !btn.contains(e.target)) {
        menu.classList.add('hidden');
        btn.setAttribute('aria-expanded', 'false');
      }
    });
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') {
        const menu = document.getElementById('app-menu-dropdown');
        const btn = document.getElementById('app-menu-btn');
        if (menu && btn && !menu.classList.contains('hidden')) {
          menu.classList.add('hidden');
          btn.setAttribute('aria-expanded', 'false');
        }
      }
    });
  