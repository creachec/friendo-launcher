use friendo_launcher_lib::media::{capture, previews};

#[tokio::test]
#[ignore = "read-only test against local captures, requires ffmpeg"]
async fn default_gallery_previews() {
    let cache = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let root = dirs::picture_dir().unwrap().join("Friendo Screenshots");
    let list = capture::scan_media_gallery_with_root(&cache, Some(&root), &[]);
    let (mut photos, mut clips, mut hdr, mut bytes, mut originals) = (0, 0, 0, 0, 0);
    let start = std::time::Instant::now();
    for item in list.iter().take(24) {
        let path = capture::checked_capture(&root, item.file_path.as_ref()).unwrap();
        let preview = previews::preview(cache.clone(), path.clone())
            .await
            .unwrap();
        let (w, h) = image::image_dimensions(&preview.path).unwrap();
        assert!(w <= 480 && h <= 270 && w > 0 && h > 0);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), item.size_bytes);
        if item.kind == "clip" {
            clips += 1;
            assert!(preview.duration.unwrap_or(0.) > 0.);
        } else {
            photos += 1;
        }
        if preview.hdr {
            hdr += 1;
        }
        bytes += std::fs::metadata(&preview.path).unwrap().len();
        originals += item.size_bytes;
    }
    println!("{photos} fotos, {clips} vídeos, {hdr} HDR. {originals} bytes de originais / {bytes} bytes de JPEG em {:?}",start.elapsed());
    let start = std::time::Instant::now();
    for item in list.iter().take(24) {
        previews::preview(cache.clone(), item.file_path.clone().into())
            .await
            .unwrap();
    }
    println!("Segunda passagem: {:?}", start.elapsed());
    assert!(!list.is_empty());
    assert!(capture::checked_capture(&root, &cache.join("no.png")).is_err());
    std::fs::remove_dir_all(cache).unwrap();
}
