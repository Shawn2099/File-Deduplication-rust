    function toggleAppMenu() {
      const menu = document.getElementById('app-menu-dropdown');
      const btn = document.getElementById('app-menu-btn');
      const isHidden = menu.classList.contains('hidden');
      menu.classList.toggle('hidden');
      btn.setAttribute('aria-expanded', String(isHidden));
    }

    function closeModal() {
      document.getElementById('activation-modal-backdrop').classList.add('hidden');
    }

    function showModal(bodyHtml, footerHtml) {
      document.getElementById('activation-modal-body').innerHTML = bodyHtml;
      document.getElementById('activation-modal-footer').innerHTML = footerHtml;
      document.getElementById('activation-modal-backdrop').classList.remove('hidden');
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
