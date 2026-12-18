# Pilote virtuel (plus tard, optionnel)

Ce dossier est réservé à un futur pilote de périphérique audio virtuel en
C/C++, basé sur l'exemple **SysVAD** de Microsoft
(<https://github.com/microsoft/Windows-driver-samples/tree/main/audio/sysvad>).

Il permettrait d'avoir des entrées et sorties virtuelles propres à mixkik
(« mixkik Stream », « mixkik Musique »…) sans VB-Cable.

## Pourquoi ce n'est pas fait maintenant

- Un pilote non signé oblige à passer Windows en **mode test**, ce que
  l'anti-triche de Call of Duty (Ricochet) refuse.
- La signature Microsoft demande un **certificat EV**, en général réservé
  aux entreprises.

La version 1 de mixkik s'appuie donc sur VB-Cable, gratuit et déjà signé.
Rien dans ce dossier n'est compilé par le workspace Cargo.
