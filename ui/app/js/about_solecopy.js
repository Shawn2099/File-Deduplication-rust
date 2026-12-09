
    function toggleAppMenu() {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function openThirdPartyModal() {
      document.getElementById('third-party-modal').classList.remove('hidden');
    }

    function closeThirdPartyModal() {
      document.getElementById('third-party-modal').classList.add('hidden');
    }

    function openEulaModal() {
      document.getElementById('eula-modal').classList.remove('hidden');
    }

    function closeEulaModal() {
      document.getElementById('eula-modal').classList.add('hidden');
    }

    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') { closeThirdPartyModal(); closeEulaModal(); }
    });
  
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
  